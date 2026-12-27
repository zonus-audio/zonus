//! What is drawn over the lanes' blocks after them: the grid over the clips and frozen blocks
//! (C++ `drawGridOverContent`), and a folded multichannel waveform's stacked edges (C++
//! `drawFoldedStack`), which the grid leaves alone.

use zonus_app_core::arrangement::{ClipBox, ClipKind};
use zonus_app_core::frozen_lane::FrozenLane;
use zonus_app_core::grid_lines::GridLineKind;
use zonus_ui::{Colour, PaintCtx, Rect};

use crate::arrangement_strips::{Lanes, colour, hline, vline};
use crate::colours::{brighter, from_argb, scaled, with_alpha};
use crate::theme::tokens as t;

/// A frozen block's fill: the track's colour darkened and desaturated towards the lane, so it
/// reads as set rather than as a clip not selected yet.
pub(crate) fn frozen_fill(f: &FrozenLane) -> Colour {
    scaled(from_argb(f.colour), 0.45, 0.55)
}

/// The two strips a folded stack's lines sit in, above and below `block` (x, y, w, h).
fn stack_strips(block: Rect) -> [Rect; 2] {
    [
        Rect::new(block.x + 4.0, block.y - 4.0, block.w - 8.0, 4.0),
        Rect::new(block.x + 4.0, block.y + block.h + 1.0, block.w - 8.0, 3.0),
    ]
}

impl Lanes {
    /// The grid over the clips and frozen blocks (C++ `drawGridOverContent`): in each block's own
    /// contrast -- white lines on a dark one, black on a light one -- and fainter than over an
    /// empty lane, since there is audio under it. An empty lane shows the grid behind it already. A
    /// spectral clip's dark body takes white lines at about half that weight: at full weight they
    /// cut a spectrogram into strips (C++ `drawGridOverContent`'s quiet pass).
    pub(crate) fn paint_grid_over_clips(&self, ctx: &mut PaintCtx) {
        let (white, black) = (Colour::rgb(0xffffff), Colour::rgb(0x000000));
        let ink = |under: Colour| zonus_ui::readable_ink(under, black, white);
        let clips = self.scene.clips.iter().map(|c| {
            let quiet = c.spectral_body && c.kind == ClipKind::Audio;
            let under = if quiet {
                white
            } else {
                ink(from_argb(c.colour))
            };
            (Rect::new(c.x, c.y, c.w, c.h), under, quiet)
        });
        // A frozen block is a block like a clip, and covers the lane's grid the same way.
        let frozen = (self.scene.frozen.iter())
            .map(|f| (Rect::new(f.x, f.y, f.w, f.h), ink(frozen_fill(f)), false));
        for (r, ink, quiet) in clips.chain(frozen) {
            for l in &self.scene.lines {
                if l.x < r.x || l.x >= r.x + r.w {
                    continue;
                }
                let alpha = match (l.kind, quiet) {
                    (GridLineKind::Sub, false) => 0.05,
                    (GridLineKind::Bar, false) => 0.15,
                    (GridLineKind::Beat, false) => 0.08,
                    (GridLineKind::Sub, true) => 0.025,
                    (GridLineKind::Bar, true) => 0.08,
                    (GridLineKind::Beat, true) => 0.045,
                };
                vline(ctx, l.x, r.y, r.y + r.h, with_alpha(ink, alpha));
            }
        }
    }

    /// A folded multichannel waveform looks stacked, like the edges of a pile of cards: two thin
    /// lines above its block and two below, each shorter than the one nearer it, in the lane's
    /// margin (C++ `drawFoldedStack`). A clip's and a frozen block's alike. With the grid drawn
    /// over the lanes the strips they sit in are kept clear of it, the gaps between the lines too,
    /// so the stack reads as one mark.
    pub(crate) fn paint_folded_stacks(&self, ctx: &mut PaintCtx) {
        let clips = (self.scene.clips.iter())
            .filter(|c| c.badges.folded > 0)
            .map(|c| (Rect::new(c.x, c.y, c.w, c.h), clip_stack_edge(c)));
        let frozen = (self.scene.frozen.iter())
            .filter(|f| f.folded > 0)
            .map(|f| {
                let mute = if f.muted { 0.45 } else { 1.0 };
                let edge = with_alpha(brighter(frozen_fill(f), 0.6), 0.8 * mute);
                (Rect::new(f.x, f.y, f.w, f.h), edge)
            });
        let (even, odd) = (colour(ctx, t::LANE_EVEN), colour(ctx, t::LANE_ODD));
        for (block, edge) in clips.chain(frozen) {
            if block.w <= 24.0 {
                continue;
            }
            if self.scene.grid_over_clips {
                for strip in stack_strips(block) {
                    let band = (self.scene.bands.iter())
                        .find(|b| strip.y >= b.y && strip.y < b.y + b.height);
                    if let Some(b) = band {
                        ctx.fill(strip, if b.even { even } else { odd });
                    }
                }
            }
            let (l, r) = (block.x, block.x + block.w);
            hline(ctx, block.y - 2.0, l + 4.0, r - 4.0, edge);
            hline(ctx, block.y - 4.0, l + 8.0, r - 8.0, edge);
            hline(ctx, block.y + block.h + 1.0, l + 4.0, r - 4.0, edge);
            hline(ctx, block.y + block.h + 3.0, l + 8.0, r - 8.0, edge);
        }
    }
}

/// A folded clip's stack edge: its colour lifted, fainter when muted.
fn clip_stack_edge(c: &ClipBox) -> Colour {
    let base = Lanes::clip_base(c);
    with_alpha(brighter(base, 0.4), if c.muted { 0.45 } else { 0.8 })
}
