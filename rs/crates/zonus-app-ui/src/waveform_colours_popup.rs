//! The range and hues of coloured waveforms, edited in a popup (the C++ `WaveformColoursEditor` in
//! its call-out, `ColourRangeEditor`, `HueRangeEditor`): under a line saying what it edits, the
//! range as a list and as the palette over a log frequency axis with a handle at each edge (for a
//! track or a clip), the hues as a list and as every hue on one bar with a handle at each end, a
//! swap, and the brightness. Renders and reports: each change is a [`ColoursAction`] the app
//! writes, then shows again through [`show_colours`].

use zonus_app_core::spectral_colours::{Palette, pure_hue};
use zonus_app_core::waveform_colours::{
    COLOUR_RANGE_MAX_HZ, COLOUR_RANGE_MIN_HZ, COLOUR_RANGE_MIN_OCTAVES, ColourRange, ColoursEdit,
    ColoursView, HueBrightness, colour_hues_presets, colour_range_presets,
};
use zonus_ui::{
    Action, Border, Button, ButtonAction, Colour, Combo, ComboAction, CursorIcon, EventCtx,
    ImageId, LayoutCtx, MeasureCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, ToggleAction, Ui, Widget, WidgetCtx, WidgetId,
    WidgetState, accesskit, tokens,
};

use crate::arrangement_strips::style;
use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

/// What the popup reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColoursAction {
    Edit(ColoursEdit),
    /// The project's colours, from a track's or a clip's editor.
    OpenProject,
}

const W: f32 = 330.0;
const PAD: f32 = 8.0;
const LABEL: f32 = 52.0;
const ROW: f32 = 22.0;
const CAPTION: f32 = 20.0;
const STRIP: f32 = 34.0;
const PROJECT: f32 = 64.0;
const SWAP: f32 = 26.0;

/// Which handle a drag holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    RangeLow,
    RangeHigh,
    HueLow,
    HueHigh,
}

#[derive(Default)]
struct Parts {
    range: Option<WidgetId>,
    hues: Option<WidgetId>,
    project: Option<WidgetId>,
    swap: Option<WidgetId>,
    even: Option<WidgetId>,
    rising: Option<WidgetId>,
}

struct Texts {
    caption: TextLayout,
    range: TextLayout,
    hues: TextLayout,
    ticks: [TextLayout; 3],
    ends: [TextLayout; 2],
}

pub struct WaveformColoursPopup {
    view: ColoursView,
    palette: Palette,
    parts: Parts,
    texts: Option<Texts>,
    grip: Option<Grip>,
    /// The handle under the pointer, drawn hot as a held one is (C++ `hovered`).
    hover: Option<Grip>,
    /// The swap button's arrows.
    swap_icon: Option<ImageId>,
}

impl WaveformColoursPopup {
    /// The editor showing `view`, its swap button drawn with `swap_icon` (named "Swap" without it).
    pub fn new(view: ColoursView, swap_icon: Option<ImageId>) -> Self {
        Self {
            swap_icon,
            palette: view.palette(),
            view,
            parts: Parts::default(),
            texts: None,
            grip: None,
            hover: None,
        }
    }

    fn has_range(&self) -> bool {
        self.view.range.is_some()
    }

    /// The range strip's ramp (popup px), and the rows below the range.
    fn range_bar(&self) -> Rect {
        let top = PAD + CAPTION + ROW + 2.0;
        Rect::new(PAD + 8.0, top + 8.0, W - 2.0 * PAD - 16.0, 12.0)
    }

    fn hues_top(&self) -> f32 {
        PAD + CAPTION
            + if self.has_range() {
                ROW + 2.0 + STRIP + 6.0
            } else {
                0.0
            }
    }

    fn hue_bar(&self) -> Rect {
        let top = self.hues_top() + ROW + 2.0;
        Rect::new(
            PAD + 8.0,
            top + 4.0,
            W - 2.0 * PAD - SWAP - 4.0 - 16.0,
            14.0,
        )
    }

    fn range_x(&self, hz: f64) -> f32 {
        let b = self.range_bar();
        let t = (hz.ln() - COLOUR_RANGE_MIN_HZ.ln())
            / (COLOUR_RANGE_MAX_HZ.ln() - COLOUR_RANGE_MIN_HZ.ln());
        b.x + t as f32 * b.w
    }

    fn range_hz(&self, x: f32) -> f64 {
        let b = self.range_bar();
        let t = f64::from((x - b.x) / b.w.max(1.0)).clamp(0.0, 1.0);
        COLOUR_RANGE_MIN_HZ * (COLOUR_RANGE_MAX_HZ / COLOUR_RANGE_MIN_HZ).powf(t)
    }

    fn hue_x(&self, hue: f64) -> f32 {
        let b = self.hue_bar();
        b.x + (hue / 360.0) as f32 * b.w
    }

    fn hue_at(&self, x: f32) -> f64 {
        let b = self.hue_bar();
        f64::from((x - b.x) / b.w.max(1.0)).clamp(0.0, 1.0) * 360.0
    }

    /// Held or under the pointer.
    fn is_hot(&self, grip: Grip) -> bool {
        self.grip == Some(grip) || (self.grip.is_none() && self.hover == Some(grip))
    }

    fn range(&self) -> Option<ColourRange> {
        self.view.range.as_ref().map(|(_, r)| *r)
    }

    /// The handle a press at `p` holds: the nearer edge of the strip or bar it lands on.
    fn grip_at(&self, p: Point) -> Option<Grip> {
        let near = |b: Rect| {
            p.y >= b.y - 8.0
                && p.y <= b.y + b.h + 14.0
                && p.x >= b.x - 8.0
                && p.x <= b.x + b.w + 8.0
        };
        if let Some(r) = self.range().filter(|_| near(self.range_bar())) {
            let (lo, hi) = (self.range_x(r.lo_hz), self.range_x(r.hi_hz));
            return Some(if (p.x - lo).abs() <= (p.x - hi).abs() {
                Grip::RangeLow
            } else {
                Grip::RangeHigh
            });
        }
        if near(self.hue_bar()) {
            let h = self.view.shown_hues;
            let (lo, hi) = (self.hue_x(h.low_hue), self.hue_x(h.high_hue));
            return Some(if (p.x - lo).abs() <= (p.x - hi).abs() {
                Grip::HueLow
            } else {
                Grip::HueHigh
            });
        }
        None
    }

    /// The handle `grip` moved to `x`: the edit it makes, if any.
    fn dragged(&self, grip: Grip, x: f32) -> Option<ColoursEdit> {
        let min = 2f64.powf(COLOUR_RANGE_MIN_OCTAVES);
        let h = self.view.shown_hues;
        Some(match grip {
            Grip::RangeLow | Grip::RangeHigh => {
                let mut r = self.range()?;
                let hz = self.range_hz(x);
                if grip == Grip::RangeLow {
                    r.lo_hz = hz.min(r.hi_hz / min);
                } else {
                    r.hi_hz = hz.max(r.lo_hz * min);
                }
                ColoursEdit::Range(r)
            }
            Grip::HueLow => ColoursEdit::Hues(self.hue_at(x), h.high_hue),
            Grip::HueHigh => ColoursEdit::Hues(h.low_hue, self.hue_at(x)),
        })
    }

    /// The view after an edit: the strips repaint; the app sets the lists and buttons
    /// ([`show_colours`]).
    pub fn set_view(&mut self, ctx: &mut WidgetCtx, view: ColoursView) {
        if view != self.view {
            self.palette = view.palette();
            self.view = view;
            ctx.request_paint();
            ctx.request_access();
        }
    }

    fn parts(&self) -> [Option<WidgetId>; 6] {
        let p = &self.parts;
        [p.range, p.hues, p.project, p.swap, p.even, p.rising]
    }
}

/// `view` shown in the open popup `popup`: its strips, lists and brightness buttons.
pub fn show_colours(ui: &mut Ui, popup: WidgetId, view: ColoursView) {
    let rising = view.shown_hues.brightness == HueBrightness::Rising;
    let lists = (
        view.range.as_ref().map(|(c, _)| c.clone()),
        view.hues.clone(),
    );
    let Some([range, hues, _, _, even, rising_btn]) =
        ui.with_widget::<WaveformColoursPopup, _>(popup, |w, ctx| {
            w.set_view(ctx, view);
            w.parts()
        })
    else {
        return;
    };
    for (id, choices) in [(range, lists.0), (hues, Some(lists.1))] {
        if let (Some(id), Some(c)) = (id, choices) {
            let items: Vec<&str> = c.items.iter().map(String::as_str).collect();
            ui.with_widget::<Combo, _>(id, |w, ctx| w.set_items(ctx, &items, c.selected));
        }
    }
    for (id, on) in [(even, !rising), (rising_btn, rising)] {
        if let Some(id) = id {
            ui.with_widget::<Button, _>(id, |w, ctx| w.set_on(ctx, on));
        }
    }
}

impl Widget for WaveformColoursPopup {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.texts = None;
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let p = &self.parts;
        let edit = if let Some(&ComboAction::Selected(i)) = action.get::<ComboAction>() {
            let (choices, edit): (_, fn(usize) -> ColoursEdit) = if Some(action.source) == p.range {
                (
                    self.view.range.as_ref().map(|(c, _)| c),
                    ColoursEdit::RangeChoice,
                )
            } else if Some(action.source) == p.hues {
                (Some(&self.view.hues), ColoursEdit::HuesChoice)
            } else {
                return false;
            };
            let Some(c) = choices else { return true };
            let presets = if Some(action.source) == p.range {
                colour_range_presets().len()
            } else {
                colour_hues_presets().len()
            };
            // Following where nothing is followed, or the value that is no preset: nothing to write.
            if (i == 0 && !c.can_follow) || i > presets {
                return true;
            }
            ColoursAction::Edit(edit(i))
        } else if action.get::<ButtonAction>().is_some() || action.get::<ToggleAction>().is_some() {
            match Some(action.source) {
                s if s == p.project => ColoursAction::OpenProject,
                s if s == p.swap => ColoursAction::Edit(ColoursEdit::Swap),
                s if s == p.even => {
                    ColoursAction::Edit(ColoursEdit::Brightness(HueBrightness::Even))
                }
                s if s == p.rising => {
                    ColoursAction::Edit(ColoursEdit::Brightness(HueBrightness::Rising))
                }
                _ => return false,
            }
        } else {
            return false;
        };
        ctx.submit(edit);
        true
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered && self.hover.take().is_some() {
            ctx.set_cursor(None);
            ctx.request_paint();
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() != Phase::Target {
            return;
        }
        let p = ctx.local(e.pos);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                let Some(grip) = self.grip_at(p) else { return };
                ctx.set_handled();
                // A double click puts back Full, or Rainbow.
                if e.click_count >= 2 {
                    self.grip = None;
                    let edit = match grip {
                        Grip::RangeLow | Grip::RangeHigh => {
                            ColoursEdit::Range(colour_range_presets()[0].1)
                        }
                        Grip::HueLow | Grip::HueHigh => {
                            let (_, lo, hi) = colour_hues_presets()[0];
                            ColoursEdit::Hues(lo, hi)
                        }
                    };
                    ctx.submit(ColoursAction::Edit(edit));
                    return;
                }
                self.grip = Some(grip);
                ctx.capture_pointer();
                if let Some(edit) = self.dragged(grip, p.x) {
                    ctx.submit(ColoursAction::Edit(edit));
                }
            }
            PointerKind::Move => {
                if let Some(edit) = self.grip.and_then(|g| self.dragged(g, p.x)) {
                    ctx.submit(ColoursAction::Edit(edit));
                    return;
                }
                // The strips resize sideways (C++ `LeftRightResizeCursor`); the nearer handle is hot.
                let hover = self.grip_at(p);
                ctx.set_cursor(hover.map(|_| CursorIcon::EwResize));
                if hover != self.hover {
                    self.hover = hover;
                    ctx.request_paint();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if self.grip.take().is_some() {
                    ctx.release_pointer();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx,
        _: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        let hues = ROW + 2.0 + STRIP + 4.0 + ROW;
        let range = if self.has_range() {
            ROW + 2.0 + STRIP + 6.0
        } else {
            0.0
        };
        Size::new(W, PAD + CAPTION + range + hues + PAD)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        if self.texts.is_none() {
            let s = WidgetState::default();
            let dim = ctx.theme().colour(t::TEXT_SECONDARY, s);
            let t = |ctx: &mut LayoutCtx, text: &str, size: f32| {
                ctx.text_layout(text, &style(size, false, dim), None)
            };
            self.texts = Some(Texts {
                caption: t(ctx, &self.view.caption.clone(), 11.0),
                range: t(ctx, "Range", 11.0),
                hues: t(ctx, "Hues", 11.0),
                ticks: ["100", "1k", "10k"].map(|l| t(ctx, l, 9.5)),
                ends: ["low", "high"].map(|l| t(ctx, l, 9.5)),
            });
        }
        let p = &mut self.parts;
        if p.hues.is_none() {
            let combo = |c: &zonus_app_core::waveform_colours::Choices, label: &str| {
                let items: Vec<&str> = c.items.iter().map(String::as_str).collect();
                Combo::new(&items, c.selected).with_label(label)
            };
            if let Some((c, _)) = &self.view.range {
                p.range = Some(ctx.add_child(combo(c, "Frequency range")));
            }
            p.hues = Some(ctx.add_child(combo(&self.view.hues, "Hues")));
            if self.view.project_button {
                p.project = Some(ctx.add_child(
                    Button::new("Project...")
                        .compact()
                        .with_tooltip("Edit the colours the whole project uses -- every track and clip without its own"),
                ));
            }
            let swap = Button::new("Swap")
                .compact()
                .with_tooltip("Swap the low and high colours");
            let swap = match self.swap_icon {
                Some(i) => swap.with_icon(i).icon_only(),
                None => swap,
            };
            p.swap = Some(ctx.add_child(swap));
            let rising = self.view.shown_hues.brightness == HueBrightness::Rising;
            p.even =
                Some(ctx.add_child(
                    Button::new("Even").latching(!rising).with_tooltip(
                        "Every hue equally bright, so none looks louder than another",
                    ),
                ));
            p.rising = Some(
                ctx.add_child(Button::new("Rising").latching(rising).with_tooltip(
                    "Darker lows, brighter highs -- reads without telling the hues apart",
                )),
            );
        }
        let x = PAD + LABEL;
        let mut y = PAD + CAPTION;
        if let Some(r) = p.range {
            ctx.place_child(r, Rect::new(x, y, W - PAD - x, ROW));
            y += ROW + 2.0 + STRIP + 6.0;
        }
        let right = if let Some(b) = p.project {
            ctx.place_child(b, Rect::new(W - PAD - PROJECT, y, PROJECT, ROW));
            PROJECT + 4.0
        } else {
            0.0
        };
        if let Some(h) = p.hues {
            ctx.place_child(h, Rect::new(x, y, W - PAD - x - right, ROW));
        }
        y += ROW + 2.0;
        if let Some(s) = p.swap {
            ctx.place_child(s, Rect::new(W - PAD - SWAP, y, SWAP, ROW));
        }
        y += STRIP + 4.0;
        let half = (W - 2.0 * PAD - 4.0) / 2.0;
        if let (Some(e), Some(r)) = (p.even, p.rising) {
            ctx.place_child(e, Rect::new(PAD, y, half, ROW));
            ctx.place_child(r, Rect::new(PAD + half + 4.0, y, half, ROW));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let border = ctx.colour(tokens::MENU_BORDER, s);
        let shadow = ctx.colour(tokens::MENU_SHADOW, s);
        ctx.shadow(
            ctx.bounds().translate(Point::new(0.0, 2.0)),
            6.0,
            6.0,
            shadow,
        );
        ctx.bordered(
            ctx.bounds(),
            6.0,
            ctx.colour(tokens::MENU_BACKGROUND, s),
            Border {
                width: 1.0,
                colour: border,
            },
        );
        let Some(texts) = &self.texts else { return };
        let white = Colour::rgb(0xffffff);
        let dim = ctx.colour(t::TEXT_SECONDARY, s);
        ctx.text(&texts.caption, Point::new(PAD, PAD + 3.0));
        if let Some(r) = self.range() {
            ctx.text(&texts.range, Point::new(PAD, PAD + CAPTION + 4.0));
            // The palette as a column at x sees it: its frequency, placed within the range.
            let b = self.range_bar();
            let (l_lo, l_hi) = (r.lo_hz.ln(), r.hi_hz.ln());
            for i in 0..b.w as i32 {
                let x = b.x + i as f32;
                let t = (self.range_hz(x).ln() - l_lo) / (l_hi - l_lo);
                ctx.fill(
                    Rect::new(x, b.y, 1.0, b.h),
                    from_argb(self.palette.at(t as f32)),
                );
            }
            ctx.stroke(
                b,
                0.0,
                Border {
                    width: 1.0,
                    colour: border,
                },
            );
            for (k, hz) in [100.0, 1000.0, 10000.0].into_iter().enumerate() {
                let x = self.range_x(hz);
                ctx.fill(Rect::new(x, b.y + b.h, 1.0, 3.0), with_alpha(dim, 0.7));
                let l = &texts.ticks[k];
                ctx.text(l, Point::new(x - l.width() / 2.0, b.y + b.h + 3.0));
            }
            for (grip, hz) in [(Grip::RangeLow, r.lo_hz), (Grip::RangeHigh, r.hi_hz)] {
                let x = self.range_x(hz);
                let ink = with_alpha(white, if self.is_hot(grip) { 1.0 } else { 0.85 });
                ctx.fill(Rect::new(x - 1.0, b.y - 2.0, 2.0, b.h + 4.0), ink);
                ctx.fill(Rect::new(x - 4.0, b.y - 7.0, 8.0, 3.0), ink);
                ctx.fill(Rect::new(x - 2.0, b.y - 4.0, 4.0, 2.0), ink);
            }
        }
        ctx.text(&texts.hues, Point::new(PAD, self.hues_top() + 4.0));
        // Every hue; what the palette leaves out dimmed, what it runs through outlined.
        let b = self.hue_bar();
        for i in 0..b.w as i32 {
            let x = b.x + i as f32;
            let (r, g, bl) = pure_hue(self.hue_at(x));
            let c = Colour::rgb(
                ((r * 255.0).round() as u32) << 16
                    | ((g * 255.0).round() as u32) << 8
                    | (bl * 255.0).round() as u32,
            );
            ctx.fill(Rect::new(x, b.y, 1.0, b.h), c);
        }
        let h = self.view.shown_hues;
        let (a, z) = (
            self.hue_x(h.low_hue.min(h.high_hue)),
            self.hue_x(h.low_hue.max(h.high_hue)),
        );
        let veil = with_alpha(ctx.colour(tokens::MENU_BACKGROUND, s), 0.72);
        ctx.fill(Rect::new(b.x, b.y, a - b.x, b.h), veil);
        ctx.fill(Rect::new(z, b.y, b.x + b.w - z, b.h), veil);
        ctx.stroke(
            Rect::new(a, b.y - 0.5, z - a, b.h + 1.0),
            0.0,
            Border {
                width: 1.0,
                colour: with_alpha(white, 0.85),
            },
        );
        for (k, (grip, hue, t)) in [
            (Grip::HueLow, h.low_hue, 0.0),
            (Grip::HueHigh, h.high_hue, 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            let x = self.hue_x(hue);
            let ink = with_alpha(white, if self.is_hot(grip) { 1.0 } else { 0.85 });
            ctx.fill(Rect::new(x - 1.0, b.y - 2.0, 2.0, b.h + 4.0), ink);
            let dot = Rect::new(x - 4.5, b.y + b.h + 3.5, 9.0, 9.0);
            ctx.rounded(dot, 4.5, from_argb(self.palette.at(t)));
            ctx.stroke(
                dot,
                4.5,
                Border {
                    width: 1.0,
                    colour: ink,
                },
            );
            let l = &texts.ends[k];
            let left_half = x < W / 2.0;
            let lx = if left_half {
                x + 7.0
            } else {
                x - 7.0 - l.width()
            };
            ctx.text(l, Point::new(lx, b.y + b.h + 2.0));
        }
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Dialog
    }

    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_label(self.view.caption.clone());
    }
}
