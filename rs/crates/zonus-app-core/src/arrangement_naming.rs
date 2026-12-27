//! What an in-place field in the arrangement is over (the C++ `app/ArrangementNaming`):
//! a name where it is painted, or one of a clip's numbers, which
//! are painted nowhere and typed in the clip's header under a caption. The field itself and where
//! it opened are the view's.

use zonus_box::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    None,
    /// An audio or MIDI clip in a track's lane: its header strip.
    Clip,
    /// A take in an open take folder: the same strip, on the take's row.
    Take,
    /// One comp's A/B/C chip in a comp's header.
    CompChip,
    /// The comp result's own name, in that header before the chips.
    CompResult,
    /// How fast the clip's own audio runs, BPM (0 = not known).
    ClipTempo,
    /// Semitones.
    ClipTranspose,
    /// Stretch the clip from its own tempo to this one.
    ClipStretchTempo,
    /// Stretch the clip to this many seconds.
    ClipStretchLength,
}

impl Kind {
    /// A number of a clip's rather than a name: no painted text under it, no next one for Tab.
    pub fn is_clip_value(self) -> bool {
        matches!(
            self,
            Kind::ClipTempo
                | Kind::ClipTranspose
                | Kind::ClipStretchTempo
                | Kind::ClipStretchLength
        )
    }
}

/// WHICH object, by value: the runtime objects behind it are rebuilt on every change, so nothing
/// held by reference would outlive the commit it causes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// The clip or take box, or the comp-group box.
    pub id: Uuid,
    /// Which comp, for a chip.
    pub index: Option<usize>,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            kind: Kind::None,
            id: Uuid::nil(),
            index: None,
        }
    }
}

impl Target {
    pub fn is_null(&self) -> bool {
        self.kind == Kind::None
    }
}
