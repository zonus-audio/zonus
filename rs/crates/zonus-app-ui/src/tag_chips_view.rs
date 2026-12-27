//! The preset tag vocabulary as chips (C++ `TagChips`), one row of them per group under the group's
//! name. The preset browser shows a count on each chip and dims
//! one that would leave nothing; the Save Chain dialog shows the bare choice. It renders and
//! reports -- what a choice means is the caller's.

use std::collections::{BTreeMap, BTreeSet};

use zonus_app_core::preset_catalog::TagGroup;
use zonus_ui::{
    EventCtx, LayoutCtx, MeasureCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, TextLayout, Widget, WidgetCtx, WidgetState, taffy,
};

use crate::colours::with_alpha;
use crate::fx_theme::tokens as t;

/// Group id to the chosen tag ids.
pub type TagSelection = BTreeMap<String, BTreeSet<String>>;

/// What the chips report: the selection after a chip was clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagChipsAction {
    Changed(TagSelection),
}

const HEADING_H: f32 = 15.0;
const CHIP_H: f32 = 20.0;
const GAP: f32 = 4.0;
const PAD: f32 = 8.0;
const COUNT_GAP: f32 = 5.0;
/// A dimmed chip's text, as C++ multiplied it.
const DIM: f32 = 0.38;

struct Chip {
    group: String,
    id: String,
    bounds: Rect,
    /// Off, chosen, dimmed.
    name: [TextLayout; 3],
    count: Option<[TextLayout; 3]>,
}

#[derive(Default)]
pub struct TagChipsView {
    vocabulary: Vec<TagGroup>,
    selection: TagSelection,
    /// Per tag id, what choosing it would leave; empty shows no counts and dims nothing.
    counts: BTreeMap<String, usize>,
    chips: Vec<Chip>,
    headings: Vec<(TextLayout, Point)>,
}

impl TagChipsView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selection(&self) -> &TagSelection {
        &self.selection
    }

    /// The groups on offer, as last set.
    pub fn vocabulary(&self) -> &[TagGroup] {
        &self.vocabulary
    }

    pub fn set_vocabulary(&mut self, ctx: &mut WidgetCtx, groups: Vec<TagGroup>) {
        self.vocabulary = groups;
        ctx.request_layout();
    }

    pub fn set_selection(&mut self, ctx: &mut WidgetCtx, selection: TagSelection) {
        self.selection = selection;
        ctx.request_paint();
    }

    pub fn set_counts(&mut self, ctx: &mut WidgetCtx, counts: BTreeMap<String, usize>) {
        if counts != self.counts {
            self.counts = counts;
            // A count changes a chip's width.
            ctx.request_layout();
        }
    }

    fn is_on(&self, group: &str, id: &str) -> bool {
        self.selection.get(group).is_some_and(|s| s.contains(id))
    }

    fn is_dim(&self, group: &str, id: &str) -> bool {
        !self.counts.is_empty() && !self.is_on(group, id) && self.counts.get(id) == Some(&0)
    }

    /// The chips and headings laid out at `width`; the height they take.
    fn arrange(&mut self, ctx: &mut WidgetCtx, width: f32) -> f32 {
        let s = WidgetState::default();
        let theme = ctx.theme();
        let dimmed = |mut st: zonus_ui::TextStyle| {
            st.colour = with_alpha(st.colour, DIM);
            st
        };
        let styles = [
            theme.text(t::CHIP_TEXT, s),
            theme.text(t::CHIP_TEXT_ON, s),
            dimmed(theme.text(t::CHIP_TEXT, s)),
        ];
        let counts = [
            theme.text(t::CHIP_COUNT, s),
            theme.text(t::CHIP_COUNT_ON, s),
            dimmed(theme.text(t::CHIP_COUNT, s)),
        ];
        let heading = theme.text(t::SMALL, s);
        self.chips.clear();
        self.headings.clear();
        let mut y = 0.0;
        for g in &self.vocabulary {
            self.headings
                .push((ctx.text_layout(&g.name, &heading, None), Point::new(0.0, y)));
            y += HEADING_H;
            let mut x = 0.0;
            for (id, name) in &g.tags {
                let name = styles.clone().map(|st| ctx.text_layout(name, &st, None));
                let count = self.counts.get(id).map(|n| {
                    let n = n.to_string();
                    counts.clone().map(|st| ctx.text_layout(&n, &st, None))
                });
                let w = name[0].width().ceil()
                    + 2.0 * PAD
                    + count
                        .as_ref()
                        .map_or(0.0, |c| c[0].width().ceil() + COUNT_GAP);
                if x > 0.0 && x + w > width {
                    x = 0.0;
                    y += CHIP_H + GAP;
                }
                self.chips.push(Chip {
                    group: g.id.clone(),
                    id: id.clone(),
                    bounds: Rect::new(x, y, w, CHIP_H),
                    name,
                    count,
                });
                x += w + GAP;
            }
            y += CHIP_H + GAP + 2.0;
        }
        y
    }
}

impl Widget for TagChipsView {
    fn measure(
        &mut self,
        _ctx: &mut MeasureCtx,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<taffy::AvailableSpace>,
    ) -> Size {
        // The height for the width: chips of about 70 px each, a heading per group.
        let width = known.width.unwrap_or(match available.width {
            taffy::AvailableSpace::Definite(w) => w,
            _ => 360.0,
        });
        let per_row = ((width + GAP) / (70.0 + GAP)).floor().max(1.0);
        let h: f32 = self
            .vocabulary
            .iter()
            .map(|g| {
                HEADING_H + (g.tags.len() as f32 / per_row).ceil().max(1.0) * (CHIP_H + GAP) + 2.0
            })
            .sum();
        Size::new(width, known.height.unwrap_or(h))
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        self.arrange(ctx, size.w);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if e.kind != PointerKind::Up(PointerButton::Primary) {
            return;
        }
        let at = ctx.local(e.pos);
        let Some(c) = self.chips.iter().find(|c| c.bounds.contains(at)) else {
            return;
        };
        let (group, id) = (c.group.clone(), c.id.clone());
        if self.is_dim(&group, &id) {
            // It would leave nothing; the count already says so.
            return;
        }
        let chosen = self.selection.entry(group).or_default();
        if !chosen.remove(&id) {
            chosen.insert(id);
        }
        ctx.request_paint();
        ctx.submit(TagChipsAction::Changed(self.selection.clone()));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        for (l, at) in &self.headings {
            ctx.text(l, Point::new(at.x, at.y + (HEADING_H - l.height()) / 2.0));
        }
        let ground = [ctx.colour(t::CHIP, s), ctx.colour(t::CHIP_ON, s)];
        let edge = [ctx.colour(t::CHIP_EDGE, s), ctx.colour(t::CHIP_EDGE_ON, s)];
        for c in &self.chips {
            let on = usize::from(self.is_on(&c.group, &c.id));
            let dim = self.is_dim(&c.group, &c.id);
            let r = c.bounds.inset(0.5);
            ctx.bordered(
                r,
                CHIP_H / 2.0,
                ground[on],
                zonus_ui::Border {
                    width: 1.0,
                    colour: edge[on],
                },
            );
            let mid = |l: &TextLayout| c.bounds.y + (CHIP_H - l.height()) / 2.0;
            let look = if dim { 2 } else { on };
            let name = &c.name[look];
            ctx.text(name, Point::new(c.bounds.x + PAD, mid(name)));
            if let Some(count) = &c.count {
                let n = &count[look];
                ctx.text(
                    n,
                    Point::new(c.bounds.x + c.bounds.w - PAD - n.width(), mid(n)),
                );
            }
        }
    }
}
