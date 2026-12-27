//! Colour > Custom... (C++ `launchColourCallout`): a picker for one clip's, track's, envelope
//! lane's or marker's colour that sets it live while it is dragged round -- so everything drawn in
//! that colour follows -- and leaves ONE undo step when it closes; closing it back on the colour it
//! opened with (Escape) leaves none.

use zonus_box::{HistoryMark, Uuid};
use zonus_model::project::Project;
use zonus_model::schema::key;

/// What a picker colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourTarget {
    Clip(Uuid),
    Track(Uuid),
    /// A comp, by its comp-group box (its colour is kept there).
    Comp(Uuid),
    Lane(Uuid),
    /// A marker, by its index in the project's list.
    Marker(i32),
}

/// The colour `target` has now, packed ARGB; 0 for "its default" (the track's, the theme's).
pub fn current(project: &Project, target: ColourTarget) -> u32 {
    let of_box = |id: Uuid| {
        project
            .graph()
            .get_box(id)
            .map_or(0, |b| zonus_model::schema::colour_argb(&b.get(key::COLOUR)))
    };
    match target {
        ColourTarget::Clip(c) => project.midi_clip(c).map_or_else(|| of_box(c), |m| m.colour),
        ColourTarget::Track(t) => of_box(t),
        ColourTarget::Comp(g) => of_box(g),
        ColourTarget::Lane(l) => project.automation_colour(l),
        ColourTarget::Marker(i) => project
            .markers()
            .markers()
            .get(i.max(0) as usize)
            .map_or(0, |m| m.colour),
    }
}

fn set(project: &mut Project, target: ColourTarget, argb: u32) {
    match target {
        ColourTarget::Clip(c) => project.set_clip_colour(c, argb),
        ColourTarget::Track(t) => project.set_track_colour(t, argb),
        ColourTarget::Comp(g) => project.set_comp_colour(g, argb),
        ColourTarget::Lane(l) => project.set_automation_colour(l, argb),
        ColourTarget::Marker(i) => project.set_marker_colour(i, argb),
    }
}

/// An open picker: what it colours, where the history stood, and the colour it opened showing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourPick {
    pub target: ColourTarget,
    mark: HistoryMark,
    /// The target's own colour, else `fallback` (a default colour is no colour to start a
    /// picker on): what Escape sends back.
    pub shown: u32,
}

impl ColourPick {
    pub fn begin(project: &Project, target: ColourTarget, fallback: u32) -> Self {
        let own = current(project, target);
        Self {
            target,
            mark: project.graph().history_mark(),
            shown: if own != 0 { own } else { fallback },
        }
    }

    /// The picker shows `argb`: the target takes it now, every change since the picker opened
    /// folded into one undo step. Back on the colour it opened showing, that step is taken back,
    /// so a cancelled picker leaves nothing behind (a default colour stays the default).
    pub fn changed(&self, project: &mut Project, argb: u32) {
        let back = |p: &mut Project| {
            while p.graph().history_mark().depth > self.mark.depth
                && p.graph().history_mark().epoch == self.mark.epoch
            {
                p.undo();
            }
        };
        if argb == self.shown {
            back(project);
            return;
        }
        set(project, self.target, argb);
        project.graph_mut().merge_history_since(self.mark);
    }
}
