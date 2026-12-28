//! The main window's status bar, painted (C++ `StatusBar::paint`): the read-outs on the left; on
//! the right the background work with its bar, left of it a macro being recorded, left of that the
//! local agent endpoint, and between them and the read-outs a report, shortened with an ellipsis
//! rather than drawn over either. A window too narrow for
//! the work bar or an indicator keeps the read-outs instead.

use zonus_app_core::status_bar::{AgentStatus, StatusScene};
use zonus_ui::{
    Colour, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, TextStyle, Widget, WidgetCtx,
    WidgetState, tokens as ui_tokens,
};

use crate::arrangement_strips::style;
use crate::theme::tokens as t;

/// The read-outs' left margin, and the gap kept beside them.
const MARGIN: f32 = 8.0;
const GAP: f32 = 24.0;
/// The work bar's own width, and the narrowest it is drawn at.
const BAR_W: f32 = 174.0;
const BAR_MIN: f32 = 80.0;

#[derive(Default)]
pub struct StatusBarView {
    scene: StatusScene,
    readouts: Option<TextLayout>,
    message: Option<TextLayout>,
    /// The width the report was last fitted to, and what of it is drawn there.
    message_room: f32,
    fitted: String,
    recording: Option<TextLayout>,
    agent: Option<TextLayout>,
    work: Option<TextLayout>,
}

fn colour(ctx: &WidgetCtx, token: &str) -> Colour {
    ctx.theme().colour(token, WidgetState::default())
}

/// The bar's text style: tabular digits, so the read-outs do not shift as their numbers change.
fn bar_style(size: f32, c: Colour) -> TextStyle {
    TextStyle {
        tabular_figures: true,
        ..style(size, false, c)
    }
}

/// `text` laid out in `room` px: whole when it fits, else as much of its start as fits with an
/// ellipsis after it; just the ellipsis when nothing more does.
pub fn fit_with_ellipsis(
    lay: &mut dyn FnMut(&str) -> TextLayout,
    text: &str,
    room: f32,
) -> (String, TextLayout) {
    let whole = lay(text);
    if whole.width() <= room {
        return (text.to_string(), whole);
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let cut = |n: usize| format!("{}\u{2026}", text[..ends[n]].trim_end());
    // The longest start that fits, by halving: widths grow with the characters kept.
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if lay(&cut(mid - 1)).width() <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let shown = if lo == 0 {
        "\u{2026}".to_string()
    } else {
        cut(lo - 1)
    };
    let l = lay(&shown);
    (shown, l)
}

impl StatusBarView {
    pub fn scene(&self) -> &StatusScene {
        &self.scene
    }

    /// How wide the read-outs are drawn.
    pub fn readouts_width(&self) -> f32 {
        self.readouts.as_ref().map_or(0.0, TextLayout::width)
    }

    /// The report as it is drawn: whole, or shortened to the room it has with an ellipsis.
    pub fn shown_message(&self) -> &str {
        &self.fitted
    }

    /// What the bar says now; laid out again only when it changed.
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: StatusScene) {
        if scene == self.scene && self.readouts.is_some() {
            return;
        }
        let (muted, text) = (colour(ctx, t::TEXT_MUTED), colour(ctx, t::TEXT));
        let mut lay = |s: &str, size: f32, c: Colour| ctx.text_layout(s, &bar_style(size, c), None);
        self.readouts = Some(lay(&scene.readouts, 12.0, muted));
        self.message = scene.message.as_deref().map(|m| lay(m, 12.0, text));
        self.fitted = scene.message.clone().unwrap_or_default();
        // Fitted to the room it has at the next layout.
        self.message_room = f32::NAN;
        self.recording = scene.recording.as_deref().map(|r| lay(r, 12.0, text));
        self.agent = scene.agent.map(|a| lay(&a.text(), 12.0, text));
        self.work = scene.work.as_ref().map(|w| lay(&w.label, 11.0, muted));
        self.scene = scene;
        ctx.request_layout();
        ctx.request_paint();
        ctx.request_access();
    }

    /// Where the work bar and the indicators go at width `w` and height `h`, and the room left
    /// between them and the read-outs.
    fn places(&self, w: f32, h: f32) -> Places {
        let text_w = self.readouts.as_ref().map_or(0.0, |l| MARGIN + l.width());
        let mut right = 0.0;
        let mut work = None;
        if let (Some(l), Some(_)) = (&self.work, &self.scene.work) {
            let label_w = l.width() + 4.0;
            let taken = BAR_W + label_w;
            let area = Rect::new(w - taken + 8.0, 5.0, taken - 16.0, h - 10.0);
            if area.w >= BAR_MIN + label_w {
                work = Some(area);
                right = taken;
            }
        }
        let mut recording = None;
        if let Some(l) = &self.recording {
            let x = w - right - 8.0 - (l.width() + 18.0);
            if x > text_w + GAP {
                recording = Some(x);
                right += l.width() + 26.0;
            }
        }
        let mut agent = None;
        if let Some(l) = &self.agent {
            let x = w - right - 8.0 - (l.width() + 18.0);
            if x > text_w + GAP {
                agent = Some(x);
                right += l.width() + 26.0;
            }
        }
        Places {
            text_w,
            right,
            work,
            recording,
            agent,
        }
    }
}

/// The bar's parts at one size.
struct Places {
    /// Where the read-outs end.
    text_w: f32,
    /// How much the right side takes.
    right: f32,
    /// The work bar's area, when it is drawn.
    work: Option<Rect>,
    /// Where the macro's dot goes.
    recording: Option<f32>,
    /// Where the agent's dot goes.
    agent: Option<f32>,
}

/// The agent's dot: orange while deletions run unconfirmed, the accent while an agent works, muted
/// while the endpoint only listens.
fn agent_token(agent: AgentStatus) -> &'static str {
    if agent.autonomous {
        t::PIP_ARM
    } else if agent.active {
        t::ACCENT
    } else {
        t::TEXT_MUTED
    }
}

fn centred_y(l: &TextLayout, h: f32) -> f32 {
    ((h - l.height()) / 2.0).round()
}

impl Widget for StatusBarView {
    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Status
    }

    /// The report while there is one, else the read-outs: what a screen reader announces.
    fn accessibility(&self, node: &mut zonus_ui::accesskit::Node) {
        node.set_label(self.scene.readouts.as_str());
        let value = match (&self.scene.message, self.scene.agent) {
            (Some(message), _) => message.clone(),
            (None, Some(agent)) => format!("{}. {}", self.scene.readouts, agent.text()),
            (None, None) => self.scene.readouts.clone(),
        };
        node.set_value(value);
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.readouts = None;
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, scene);
    }

    /// The report fitted to the room left for it, with an ellipsis when it is longer.
    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let Some(message) = self.scene.message.clone() else {
            return;
        };
        let Places { text_w, right, .. } = self.places(size.w, size.h);
        let room = ((size.w - right - 8.0) - (text_w + GAP)).max(0.0);
        if room == self.message_room {
            return;
        }
        self.message_room = room;
        let style = bar_style(12.0, ctx.theme().colour(t::TEXT, WidgetState::default()));
        let mut lay = |s: &str| ctx.text_layout(s, &style, None);
        let (shown, l) = fit_with_ellipsis(&mut lay, &message, room);
        (self.fitted, self.message) = (shown, Some(l));
        ctx.request_paint();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        let (w, h) = (size.w, size.h);
        let tone = |ctx: &PaintCtx, token: &str| ctx.colour(token, WidgetState::default());
        ctx.fill(Rect::new(0.0, 0.0, w, h), tone(ctx, ui_tokens::DOCK_HEADER));
        ctx.fill(Rect::new(0.0, 0.0, w, 1.0), tone(ctx, t::DIVIDER));
        if let Some(l) = &self.readouts {
            ctx.text(l, Point::new(MARGIN, centred_y(l, h)));
        }
        let Places {
            text_w,
            right,
            work: work_area,
            recording: recording_x,
            agent: agent_x,
        } = self.places(w, h);

        // The work, on the right and only while there is some.
        if let (Some(l), Some(work), Some(area)) = (&self.work, &self.scene.work, work_area) {
            let label_w = l.width() + 4.0;
            ctx.text(l, Point::new(area.right() - l.width(), centred_y(l, h)));
            let bar = Rect::new(area.x, area.y, area.w - label_w - 6.0, area.h);
            ctx.rounded(bar, 2.0, tone(ctx, t::METER_TROUGH));
            let done = work.fraction.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
            if done > 0.0 {
                let fill = Rect::new(bar.x, bar.y, (bar.w * done).max(2.0), bar.h);
                ctx.rounded(fill, 2.0, tone(ctx, t::ACCENT));
            }
        }

        // A macro being recorded: a dot in the record colour and its count, left of the work.
        if let (Some(l), Some(x)) = (&self.recording, recording_x) {
            let dot = Rect::new(x + 1.0, (h - 8.0) / 2.0, 8.0, 8.0);
            ctx.rounded(dot, 4.0, tone(ctx, t::RECORD));
            ctx.text(l, Point::new(x + 16.0, centred_y(l, h)));
        }

        // The local agent endpoint, left of the macro.
        if let (Some(l), Some(agent), Some(x)) = (&self.agent, self.scene.agent, agent_x) {
            let dot = Rect::new(x + 1.0, (h - 8.0) / 2.0, 8.0, 8.0);
            ctx.rounded(dot, 4.0, tone(ctx, agent_token(agent)));
            ctx.text(l, Point::new(x + 16.0, centred_y(l, h)));
        }

        // The report, right-aligned between the read-outs and the rest.
        if let Some(l) = &self.message {
            let area = Rect::new(text_w + GAP, 0.0, (w - right - 8.0) - (text_w + GAP), h);
            if area.w > 0.0 {
                ctx.push_clip(area, 0.0);
                let x = (area.right() - l.width()).max(area.x);
                ctx.text(l, Point::new(x, centred_y(l, h)));
                ctx.pop_clip();
            }
        }
    }
}
