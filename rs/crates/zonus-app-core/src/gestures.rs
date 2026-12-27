//! Gesture roles resolved into intents: what the modifiers held during a
//! gesture mean, read from the keymap once, at the edge, so the gesture code never asks which key
//! means what.

use crate::keymap::KeyMap;
use crate::keymap_defaults::{SCOPES, role};
use crate::keys::Mods;
use crate::point_lane::ClickMods;

/// The modifiers held during a gesture, read through the keymap's roles.
#[derive(Clone, Copy)]
pub struct Held<'a> {
    map: &'a KeyMap,
    mods: Mods,
}

/// What a turn of the wheel does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wheel {
    /// Zoom the lanes' height (`wheel.zoomV`).
    ZoomV,
    /// Zoom the time axis (`wheel.zoomH`).
    ZoomH,
    /// Scroll by (dx, dy) pixels, a vertical turn made sideways by `wheel.sideways`.
    Scroll { dx: f32, dy: f32 },
}

impl<'a> Held<'a> {
    pub fn new(map: &'a KeyMap, mods: Mods) -> Self {
        Self { map, mods }
    }

    /// Whether role `id` is active.
    pub fn is(&self, id: &str) -> bool {
        self.map.gesture_active(id, self.mods)
    }

    /// Nothing held: the plain gesture.
    pub fn plain(&self) -> bool {
        self.mods == Mods::NONE
    }

    /// A press that adds to the selection: toggled or extended.
    pub fn adds_to_selection(&self) -> bool {
        self.is(role::SELECT_TOGGLE) || self.is(role::SELECT_RANGE)
    }

    /// A click in a lane of points (the tempo lane, an envelope).
    pub fn lane_click(&self) -> ClickMods {
        ClickMods {
            point_tool: self.is(role::POINT_TOOL),
            select_toggle: self.is(role::SELECT_TOGGLE),
            free_place: self.is(role::FREE_PLACE),
            toggle_shape: self.is(role::TOGGLE_SHAPE),
            popup: false,
        }
    }

    /// A turn of the wheel by (dx, dy) pixels, as the C++ panel read it: the vertical zoom first,
    /// then the horizontal one (both on a vertical turn only), else a scroll.
    pub fn wheel(&self, dx: f32, dy: f32) -> Wheel {
        if self.is(role::WHEEL_ZOOM_V) && dy != 0.0 {
            Wheel::ZoomV
        } else if self.is(role::WHEEL_ZOOM_H) && dy != 0.0 {
            Wheel::ZoomH
        } else if self.is(role::WHEEL_SIDEWAYS) && dx == 0.0 {
            Wheel::Scroll { dx: dy, dy: 0.0 }
        } else {
            Wheel::Scroll { dx, dy }
        }
    }
}

/// The role that would share a modifier set with `id` if `id` took `mods`: one read in the same
/// scope with exactly those modifiers. The Shortcuts tab refuses such a change, naming it.
pub fn conflict(map: &KeyMap, id: &str, mods: Mods) -> Option<&'static str> {
    SCOPES
        .iter()
        .filter(|(_, _, roles)| roles.contains(&id))
        .flat_map(|(_, _, roles)| roles.iter())
        .find(|r| **r != id && map.gesture(r) == mods)
        .copied()
}
