//! The metronome's per-project accent patterns (`ProjectMetronome.cpp`), and where an import puts
//! media (`mediaTargetForImport`).

use std::path::PathBuf;

use zonus_box::{Change, ChangeKind, json};

use super::Project;
use crate::click_notes::Pattern;
use crate::metronome_patterns::{PatternOverrides, overrides_from_value, overrides_to_value};
use crate::schema::key;
use crate::scratch_media;
use crate::timeline::TimeSignature;

/// Where an import writes media and peaks, and whether that is the scratch folder of a project
/// that has never been saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaTarget {
    pub media: PathBuf,
    pub peaks: PathBuf,
    pub scratch: bool,
}

impl Project {
    pub fn metronome_pattern_overrides(&self) -> PatternOverrides {
        overrides_from_value(&self.root_value(key::METRONOME_PATTERNS))
    }

    /// Sets (or, with `None`, removes) this song's pattern for a signature: one undo step, and none
    /// when nothing moved.
    pub fn set_metronome_pattern_override(
        &mut self,
        sig: TimeSignature,
        pattern: Option<&Pattern>,
    ) {
        if self.root_box().is_none() {
            return;
        }
        let mut o = self.metronome_pattern_overrides();
        match pattern {
            Some(p) => o.set(sig, p),
            None => o.remove(sig),
        }
        let next = overrides_to_value(&o); // a fresh object, in score order
        let text = |v| json::to_string(v, json::Spacing::Pretty);
        if text(&next) == text(&self.root_value(key::METRONOME_PATTERNS)) {
            return;
        }
        let root = self.root;
        self.graph.begin_transaction();
        self.graph.set(root, key::METRONOME_PATTERNS, next);
        self.graph.commit_transaction();
    }

    /// Whether these changes may have moved the project's click: a reset, a `metronome...` key on
    /// the root, or (empty) not knowing.
    pub fn change_touches_metronome(&self, changes: &[Change]) -> bool {
        changes.is_empty()
            || changes.iter().any(|c| {
                c.kind == ChangeKind::Reset
                    || (c.kind == ChangeKind::Set
                        && c.box_id == self.root
                        && c.key.starts_with("metronome"))
            })
    }

    /// Saved: the bundle's own folders. Never saved: a scratch folder shaped like a bundle.
    pub fn media_target_for_import(&self) -> MediaTarget {
        if let (Some(media), Some(peaks)) = (self.media_dir(), self.peaks_dir()) {
            return MediaTarget {
                media: media.to_path_buf(),
                peaks: peaks.to_path_buf(),
                scratch: false,
            };
        }
        let root = scratch_media::dir_for(self.project_id());
        MediaTarget {
            media: root.join("media"),
            peaks: root.join("peaks"),
            scratch: true,
        }
    }
}
