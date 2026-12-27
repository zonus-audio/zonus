//! Clip painting order on the lanes strip, including the take-to-track preview.
use super::Lanes;
use zonus_app_core::arrangement::{ClipBox, ClipKind};
use zonus_ui::{Border, Colour, PaintCtx, Rect};

impl Lanes {
    pub(super) fn paint_blocks(
        &mut self,
        ctx: &mut PaintCtx,
        accent: Colour,
        note: Colour,
        text: Colour,
    ) {
        self.chip_hits.clear();
        let ghost = self.scene.track_ghost.as_ref();
        let overlaps_preview = |c: &ClipBox| {
            ghost.is_some_and(|g| {
                c.x < g.x + g.w && g.x < c.x + c.w && c.y < g.y + g.h && g.y < c.y + c.h
            })
        };
        let details = |ctx: &mut PaintCtx, i: usize, c: &ClipBox| {
            if !c.media_missing {
                Self::paint_loop_seams(ctx, c);
                if let Some(band) = &c.warp {
                    crate::arrangement_warp_paint::paint_warp(ctx, band, self.warps[i].as_ref());
                }
            }
        };
        let mut paint_blocks = |ctx: &mut PaintCtx, above_ghost: bool| {
            for (i, (c, name)) in self.scene.clips.iter().zip(&self.shown).enumerate() {
                if (c.kind == ClipKind::Comp && overlaps_preview(c)) != above_ghost {
                    continue;
                }
                let head = self.heads.get(i).and_then(Option::as_ref);
                let badges = self.badges.get(i).and_then(Option::as_ref);
                for (r, index) in Self::paint_clip(
                    ctx,
                    c,
                    (name.as_ref(), badges),
                    head,
                    (accent, note, text),
                    (i, &self.images, self.freq_labels.as_ref()),
                ) {
                    self.chip_hits.push((r, c.id, index));
                }
                if let Some((r, on)) = c.loop_badge.filter(|_| !c.media_missing) {
                    Self::paint_loop_badge(ctx, c, r, on, self.loop_icon);
                }
                if overlaps_preview(c) {
                    details(ctx, i, c);
                }
            }
        };
        paint_blocks(ctx, false);
        if let Some(c) = ghost {
            Self::paint_clip(
                ctx,
                c,
                (self.track_ghost_name.as_ref(), None),
                None,
                (accent, note, text),
                (
                    self.scene.clips.len(),
                    &self.images,
                    self.ghost_freq_labels.as_ref(),
                ),
            );
            ctx.stroke(
                Rect::new(c.x, c.y, c.w, c.h.max(1.0)),
                0.0,
                Border {
                    width: 1.0,
                    colour: accent,
                },
            );
            paint_blocks(ctx, true);
        }
        self.paint_folded_stacks(ctx);
        if self.scene.grid_over_clips {
            self.paint_grid_over_clips(ctx);
        }
        for (i, c) in self.scene.clips.iter().enumerate() {
            if !overlaps_preview(c) {
                details(ctx, i, c);
            }
        }
    }

    /// The clip or take aimed at the scene's `k`th folder, where it would land (C++
    /// `ArrangementViewPaintGrid.cpp:705`): drawn as the clip it is at its opacity, over the
    /// folder's strip and rows, and outlined in the accent.
    pub(super) fn paint_fold_ghost(
        &self,
        ctx: &mut PaintCtx,
        k: usize,
        (accent, note, text): (Colour, Colour, Colour),
    ) {
        let Some(c) = self.scene.folds.get(k).and_then(|f| f.ghost.as_ref()) else {
            return;
        };
        let name = self.fold_ghost_names.get(k).and_then(Option::as_ref);
        let slot = crate::spectro_images::fold_ghost_slot(&self.scene, k);
        Self::paint_clip(
            ctx,
            c,
            (name, None),
            None,
            (accent, note, text),
            (slot, &self.images, self.ghost_freq_labels.as_ref()),
        );
        ctx.stroke(
            Rect::new(c.x, c.y, c.w, c.h.max(1.0)),
            0.0,
            Border {
                width: 1.0,
                colour: accent,
            },
        );
    }
}
