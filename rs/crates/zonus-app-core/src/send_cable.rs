//! A send made by dragging a cable from one track onto another (the C++ `ui::sendcable`).
//! A cable starts on the green half of a track's S/R pad (a send
//! FROM it) or on the blue half (a send INTO it, from the track it is dropped on), and is dropped
//! on a track's header. When the track it starts on is part of a multi-selection, the cable is the
//! whole selection's.
//!
//! What a drop would do and whether it may is `zonus_model::sendroute`'s -- the verdict the menus
//! show and the call they make -- so a target that lit up makes exactly that send.
//!
//! **Armed, not started.** A press that never moves is a click and opens the half's list; the cable
//! starts once the press has moved a few pixels.
//!
//! Not yet: a cable crossing into the mixer, or starting on a mixer strip.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::sendroute::{self, Verdict};

/// How far a press travels before it is a drag rather than a click.
pub const SLACK: f32 = 5.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// The track the cable was pulled from: where it is drawn from.
    pub track: Uuid,
    /// From the blue half: the track it is dropped on is the one that sends.
    pub receive: bool,
    /// Every selected track, `track` among them, when it was pulled from a selection of more than
    /// one; empty for `track` alone.
    pub group: Vec<Uuid>,
}

impl Source {
    /// The cable a press on `track`'s pad pulls: the selection's, when the track is in one of more
    /// than one -- a selection the pressed track is not in is not what the press is about.
    pub fn pulled_from(track: Uuid, receive: bool, selection: &[Uuid]) -> Self {
        let group = if selection.len() > 1 && selection.contains(&track) {
            selection.to_vec()
        } else {
            Vec::new()
        };
        Self {
            track,
            receive,
            group,
        }
    }

    /// Every track the cable speaks for.
    pub fn members(&self) -> Vec<Uuid> {
        if self.group.is_empty() {
            vec![self.track]
        } else {
            self.group.clone()
        }
    }

    /// Every send a drop on `target` would make, as (source, target) pairs. A selection dropped on
    /// one of its own tracks means the others; a cable of one track keeps its pair even onto
    /// itself, so the target says why not.
    pub fn routes(&self, target: Uuid) -> Vec<(Uuid, Uuid)> {
        let from = self.members();
        let one = from.len() == 1;
        from.into_iter()
            .filter(|&m| m != target || one)
            .map(|m| {
                if self.receive {
                    (target, m)
                } else {
                    (m, target)
                }
            })
            .collect()
    }

    pub fn allowed_count(&self, p: &Project, target: Uuid) -> usize {
        self.routes(target)
            .into_iter()
            .filter(|&(a, b)| sendroute::check(p, a, b) == Verdict::Ok)
            .count()
    }

    /// `Ok` when a drop would make at least one send; otherwise the first refusal.
    pub fn verdict(&self, p: &Project, target: Uuid) -> Verdict {
        let mut first = None;
        for (a, b) in self.routes(target) {
            match sendroute::check(p, a, b) {
                Verdict::Ok => return Verdict::Ok,
                v => {
                    first.get_or_insert(v);
                }
            }
        }
        first.unwrap_or(Verdict::Itself)
    }

    /// The drop: the default send for every route allowed, pre-fader when asked (⌥ on the
    /// release), as ONE undo step. How many were made.
    pub fn drop_on(&self, p: &mut Project, target: Uuid, pre_fader: bool) -> i32 {
        sendroute::add_all_if_allowed(p, &self.routes(target), pre_fader)
    }

    /// What a target says while the cable is over it: "Vox → Reverb", "3 tracks → Reverb", "2 of 3
    /// tracks → Reverb" -- or "✕ " and why not. Inter has no ✕: it comes from the symbols font
    /// zonus-ui bundles after it (v0.14.0).
    pub fn label(&self, p: &Project, target: Uuid) -> String {
        let v = self.verdict(p, target);
        if v != Verdict::Ok {
            return format!("\u{2715} {}", sendroute::reason(v));
        }
        let name = |t: Uuid| p.track_name(t);
        let rs = self.routes(target);
        if let [(a, b)] = rs.as_slice() {
            return format!("{} \u{2192} {}", name(*a), name(*b));
        }
        let ok = self.allowed_count(p, target);
        let many = if ok == rs.len() {
            format!("{ok} tracks")
        } else {
            format!("{ok} of {} tracks", rs.len())
        };
        if self.receive {
            format!("{} \u{2192} {many}", name(target))
        } else {
            format!("{many} \u{2192} {}", name(target))
        }
    }

    /// What travels with the pointer: "Vox →" from a green half, "→ Reverb" from a blue one,
    /// "3 tracks →" from a selection.
    pub fn chip_text(&self, p: &Project) -> String {
        let from = self.members();
        let name = if from.len() > 1 {
            format!("{} tracks", from.len())
        } else {
            p.track_name(self.track)
        };
        if self.receive {
            format!("\u{2192} {name}")
        } else {
            format!("{name} \u{2192}")
        }
    }
}

/// A cable in the hand: armed by the press, started once it moved past `SLACK`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CableDrag {
    pub source: Source,
    /// Where it was pressed and where the pointer is, in the header column's pixels.
    pub from: (f32, f32),
    pub at: (f32, f32),
    pub started: bool,
    /// Whether each track would take it: decided once, at the press -- the project does not change
    /// while the cable is in the air.
    pub allowed: Vec<(Uuid, bool)>,
    /// The track under the pointer and what it says.
    pub hover: Option<(Uuid, String)>,
    pub chip: String,
}

impl CableDrag {
    pub fn arm(p: &Project, source: Source, x: f32, y: f32) -> Self {
        let allowed = p
            .tracks()
            .into_iter()
            .map(|t| (t, source.verdict(p, t) == Verdict::Ok))
            .collect();
        let chip = source.chip_text(p);
        Self {
            source,
            from: (x, y),
            at: (x, y),
            started: false,
            allowed,
            hover: None,
            chip,
        }
    }

    /// The pointer at (x, y), over `hover`'s header if any. True while the cable is in the air.
    pub fn drag_to(&mut self, p: &Project, x: f32, y: f32, hover: Option<Uuid>) -> bool {
        self.at = (x, y);
        if !self.started {
            let (dx, dy) = (x - self.from.0, y - self.from.1);
            self.started = dx.hypot(dy) >= SLACK;
        }
        if self.started && self.hover.as_ref().map(|h| h.0) != hover {
            self.hover = hover.map(|t| (t, self.source.label(p, t)));
        }
        self.started
    }

    /// The same cable seen from a view whose pixels are this one's moved by (dx, dy): one cable in
    /// the air over two views, each drawing its own part of it (C++ drags one image over the
    /// window).
    pub fn moved_by(&self, dx: f32, dy: f32) -> Self {
        Self {
            from: (self.from.0 + dx, self.from.1 + dy),
            at: (self.at.0 + dx, self.at.1 + dy),
            ..self.clone()
        }
    }

    pub fn allows(&self, track: Uuid) -> bool {
        self.allowed.iter().any(|&(t, ok)| t == track && ok)
    }
}

/// A header row or a mixer strip while a cable is in the air: every track says at once whether it
/// takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CableTarget {
    /// A strip's left edge and width; a header row's are 0, the whole column.
    pub x: f32,
    pub width: f32,
    pub y: f32,
    pub height: f32,
    pub allowed: bool,
    pub hovered: bool,
}

/// The cable as the header column draws it (C++ `paintTarget` and the cable overlay).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CableScene {
    pub from: (f32, f32),
    pub to: (f32, f32),
    /// From the blue half: the cable and the outlines are blue, else green.
    pub receive: bool,
    pub targets: Vec<CableTarget>,
    /// What the hovered target says.
    pub label: Option<String>,
    pub chip: String,
}

impl CableDrag {
    /// The scene over `rows` (each track's id, y and height in the column), once started.
    pub fn scene(&self, rows: &[(Uuid, f32, f32)]) -> Option<CableScene> {
        if !self.started {
            return None;
        }
        let hovered = self.hover.as_ref().map(|h| h.0);
        Some(CableScene {
            from: self.from,
            to: self.at,
            receive: self.source.receive,
            targets: rows
                .iter()
                .map(|&(t, y, height)| CableTarget {
                    x: 0.0,
                    width: 0.0,
                    y,
                    height,
                    allowed: self.allows(t),
                    hovered: hovered == Some(t),
                })
                .collect(),
            label: self.hover.as_ref().map(|h| h.1.clone()),
            chip: self.chip.clone(),
        })
    }
}

impl CableDrag {
    /// The scene over the mixer's `strips` (each track's id and strip), once started.
    pub fn strip_scene(&self, strips: &[(Uuid, crate::geometry::Rect)]) -> Option<CableScene> {
        let rows: Vec<(Uuid, f32, f32)> = strips
            .iter()
            .map(|(t, r)| (*t, r.y as f32, r.h as f32))
            .collect();
        let mut scene = self.scene(&rows)?;
        for (target, (_, r)) in scene.targets.iter_mut().zip(strips) {
            target.x = r.x as f32;
            target.width = r.w as f32;
        }
        Some(scene)
    }
}
