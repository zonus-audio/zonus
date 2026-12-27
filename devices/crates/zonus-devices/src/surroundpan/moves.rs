//! Where the Surround Pan's pucks go when one is dragged (C++ `SurroundPanMoves.h`):
//! alone, all together (Link), or with its partner mirrored across
//! the centre line (Mirror). Arithmetic, so it is tested as numbers; the editor writes the answer to
//! the parameters with every gesture it touches open, one undo step.

use super::MAX_INPUTS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMode {
    Off,
    Link,
    Mirror,
}

impl LinkMode {
    pub fn of(index: i32) -> LinkMode {
        match index.clamp(0, 2) {
            1 => LinkMode::Link,
            2 => LinkMode::Mirror,
            _ => LinkMode::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Puck {
    pub x: f32,
    pub y: f32,
    pub h: f32,
}

pub type Pucks = [Puck; MAX_INPUTS];

/// A puck's mirror partner: 1 and 2, 3 and 4, and so on, a stereo pair each. `None` when the
/// partner is not among the `count` in use.
pub fn partner_of(puck: usize, count: usize) -> Option<usize> {
    let p = puck ^ 1;
    (p < count).then_some(p)
}

/// Every puck after `dragged` is dragged to (x, y) in the room (-1..1 on both). Link moves the group
/// by the same offset and stops it, whole, at the wall: no puck is squashed against it while the
/// others carry on. Mirror puts the partner at (-x, y).
pub fn drag(
    mut pucks: Pucks,
    count: usize,
    dragged: usize,
    x: f32,
    y: f32,
    mode: LinkMode,
) -> Pucks {
    let count = count.clamp(1, MAX_INPUTS);
    if dragged >= count {
        return pucks;
    }
    let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));

    if mode == LinkMode::Link {
        // The offset the whole group can take.
        let (mut dx, mut dy) = (x - pucks[dragged].x, y - pucks[dragged].y);
        for p in &pucks[..count] {
            dx = dx.clamp(-1.0 - p.x, 1.0 - p.x);
            dy = dy.clamp(-1.0 - p.y, 1.0 - p.y);
        }
        for p in &mut pucks[..count] {
            p.x += dx;
            p.y += dy;
        }
        return pucks;
    }

    pucks[dragged].x = x;
    pucks[dragged].y = y;
    if mode == LinkMode::Mirror
        && let Some(p) = partner_of(dragged, count)
    {
        pucks[p].x = -x;
        pucks[p].y = y;
    }
    pucks
}

/// The same for a height (0..1), as the side view drags it: Link raises the group together, Mirror
/// gives the partner the same height.
pub fn lift(mut pucks: Pucks, count: usize, dragged: usize, h: f32, mode: LinkMode) -> Pucks {
    let count = count.clamp(1, MAX_INPUTS);
    if dragged >= count {
        return pucks;
    }
    let h = h.clamp(0.0, 1.0);

    if mode == LinkMode::Link {
        let mut dh = h - pucks[dragged].h;
        for p in &pucks[..count] {
            dh = dh.clamp(-p.h, 1.0 - p.h);
        }
        for p in &mut pucks[..count] {
            p.h += dh;
        }
        return pucks;
    }

    pucks[dragged].h = h;
    if mode == LinkMode::Mirror
        && let Some(p) = partner_of(dragged, count)
    {
        pucks[p].h = h;
    }
    pucks
}
