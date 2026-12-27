//! What the dynamics editors draw alike: the -60 to 0 dB plot with its grid and labels, the grab
//! handles and the sidechain banner (C++ `ui::plot`, `parts::drawDetectorBanner`). The
//! gain-reduction meter beside it is `zonus_device_ui::gain_reduction`.

use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, TextLayout};

pub const MIN_DB: f32 = -60.0;
pub const MAX_DB: f32 = 0.0;
const GRID_DB: f32 = 12.0;
/// The plot's room for a handle at its edge (C++ `plot::kEdgeInset`).
const INSET: f32 = 7.0;
pub const GRAB_R: f32 = 11.0;
pub const METER_W: f32 = 58.0;
pub const GAP: f32 = 8.0;

/// The plot's area and the meter's in a picture `w` x `h`.
pub fn areas(w: f32, h: f32) -> (Rect, Rect) {
    (
        Rect::new(0.0, 0.0, (w - METER_W - GAP).max(1.0), h),
        Rect::new(w - METER_W, 0.0, METER_W, h),
    )
}

fn interior(area: Rect) -> Rect {
    Rect::new(
        area.x + INSET,
        area.y + INSET,
        area.w - 2.0 * INSET,
        area.h - 2.0 * INSET,
    )
}

pub fn x_for(area: Rect, db: f32) -> f32 {
    let i = interior(area);
    i.x + (db - MIN_DB) / (MAX_DB - MIN_DB) * i.w
}

pub fn y_for(area: Rect, db: f32) -> f32 {
    let i = interior(area);
    i.y + i.h - (db - MIN_DB) / (MAX_DB - MIN_DB) * i.h
}

pub fn db_at_x(area: Rect, x: f32) -> f32 {
    let i = interior(area);
    MIN_DB + (x - i.x) / i.w * (MAX_DB - MIN_DB)
}

pub fn db_at_y(area: Rect, y: f32) -> f32 {
    let i = interior(area);
    MIN_DB + (i.y + i.h - y) / i.h * (MAX_DB - MIN_DB)
}

pub fn near(a: Point, b: Point, r: f32) -> bool {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt() <= r
}

/// The plot's laid-out text: the grid labels, the axes' names, the banner.
#[derive(Default)]
pub struct Labels {
    grid: Vec<(TextLayout, f32, bool)>,
    x_name: Option<TextLayout>,
    y_name: Option<TextLayout>,
    banner: Option<(TextLayout, bool)>,
}

impl Labels {
    pub fn layout(
        ctx: &mut LayoutCtx,
        x_name: &str,
        y_name: &str,
        listening: bool,
        external: bool,
    ) -> Self {
        let pal = Palette::of(ctx.theme());
        let mut grid = Vec::new();
        let mut db = MIN_DB;
        while db <= MAX_DB + 0.01 {
            let t = text_in(ctx, &format!("{}", db as i32), 10.0, pal.text_dim);
            if db > MIN_DB + 0.01 {
                grid.push((t.clone(), db, true));
            }
            if db < MAX_DB - 0.01 {
                grid.push((t, db, false));
            }
            db += GRID_DB;
        }
        let banner = (listening || external).then(|| {
            let text = if listening {
                "SIDECHAIN LISTEN \u{2014} monitoring the detector, not the output"
            } else {
                "EXTERNAL SIDECHAIN \u{2014} the detector is listening to another track"
            };
            (bold_text_in(ctx, text, 10.5, pal.panel), listening)
        });
        Self {
            grid,
            x_name: Some(bold_text_in(ctx, x_name, 10.0, pal.text_dim)),
            y_name: Some(bold_text_in(ctx, y_name, 10.0, pal.text_dim)),
            banner,
        }
    }
}

/// The plot's ground and grid.
pub fn paint_ground(ctx: &mut PaintCtx, area: Rect, pal: &Palette) {
    ctx.fill(area, pal.well);
    let mut db = MIN_DB;
    while db <= MAX_DB + 0.01 {
        let (x, y) = (x_for(area, db).round(), y_for(area, db).round());
        ctx.fill(Rect::new(x, area.y, 1.0, area.h), pal.divider);
        ctx.fill(Rect::new(area.x, y, area.w, 1.0), pal.divider);
        db += GRID_DB;
    }
}

/// A grab dot: filled while hovered or held, hollow otherwise.
pub fn paint_handle(ctx: &mut PaintCtx, c: Point, active: bool, pal: &Palette) {
    let r = Rect::new(c.x - 5.0, c.y - 5.0, 10.0, 10.0);
    if active {
        ctx.rounded(r, 5.0, pal.text);
    } else {
        ctx.stroke(
            r,
            5.0,
            Border {
                width: 1.5,
                colour: pal.accent,
            },
        );
    }
}

/// The operating point.
pub fn paint_point(ctx: &mut PaintCtx, at: Point, pal: &Palette) {
    ctx.rounded(Rect::new(at.x - 4.0, at.y - 4.0, 8.0, 8.0), 4.0, pal.play);
}

/// The plot's frame, its labels and the banner, over what was drawn.
pub fn paint_frame(ctx: &mut PaintCtx, area: Rect, labels: &Labels, pal: &Palette) {
    ctx.stroke(
        area,
        0.0,
        Border {
            width: 1.0,
            colour: pal.divider,
        },
    );
    let (left, right, top, bottom) = (area.x, area.x + area.w, area.y, area.y + area.h);
    for (t, db, x_axis) in &labels.grid {
        if *x_axis {
            let x = x_for(area, *db) - t.width() / 2.0;
            ctx.text(t, Point::new(x.round(), bottom - t.height() - 1.0));
        } else {
            let y = y_for(area, *db) - t.height();
            ctx.text(t, Point::new(left + 3.0, y.round()));
        }
    }
    if let Some(t) = &labels.x_name {
        ctx.text(
            t,
            Point::new(right - 3.0 - t.width(), bottom - t.height() - 1.0),
        );
    }
    if let Some(t) = &labels.y_name {
        ctx.text(t, Point::new(left + 3.0, top + 2.0));
    }
    if let Some((b, listening)) = &labels.banner {
        let band = Rect::new(left + 1.0, top + 1.0, area.w - 2.0, 16.0);
        let colour = if *listening {
            pal.accent.with_alpha(191)
        } else {
            pal.marker.with_alpha(179)
        };
        ctx.fill(band, colour);
        ctx.text(
            b,
            Point::new(
                (band.x + (band.w - b.width()) / 2.0).round(),
                (band.y + (band.h - b.height()) / 2.0).round(),
            ),
        );
    }
}
