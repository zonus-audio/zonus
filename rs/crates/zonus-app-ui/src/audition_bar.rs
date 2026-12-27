//! The Browser's audition bar (C++ `AuditionBar`): play and stop, the file's name, and its whole
//! waveform with the playhead, where a press or a drag seeks. A sweep shows while the file loads;
//! a Project Media row shows its waveform as soon as it is chosen (`show_file`).

use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Container, EventCtx, Label, PaintCtx, PointerButton,
    PointerEvent, PointerKind, Rect, Ui, Widget, WidgetCtx, WidgetId, WidgetState,
};

use crate::arrangement::{grow, grow_row};
use crate::fx_theme::tokens as t;

#[derive(Clone, Debug, PartialEq)]
pub enum AuditionAction {
    Play,
    Stop,
    /// A place in the file, 0..1.
    Seek(f64),
}

/// The waveform: mono peaks, the playhead, the press that seeks.
#[derive(Default)]
struct Wave {
    peaks: Vec<f32>,
    /// 0..1, or none while stopped.
    progress: Option<f64>,
    loading: bool,
    dragging: bool,
}

impl Wave {
    fn seek(&self, ctx: &mut EventCtx, x: f32) {
        let w = ctx.size().w.max(1.0);
        ctx.submit(AuditionAction::Seek(f64::from((x / w).clamp(0.0, 1.0))));
    }
}

impl Widget for Wave {
    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        // While it loads too: the place is the file's, not its picture's (C++ `seekFromMouse`).
        if self.peaks.is_empty() && !self.loading {
            return;
        }
        let x = ctx.local(e.pos).x;
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                self.dragging = true;
                ctx.capture_pointer();
                self.seek(ctx, x);
            }
            PointerKind::Move if self.dragging => self.seek(ctx, x),
            PointerKind::Up(PointerButton::Primary) => {
                self.dragging = false;
                ctx.release_pointer();
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let size = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, size.w, size.h), ctx.colour(t::BLOCK, s));
        let ink = ctx.colour(t::ACCENT, s);
        let mid = size.h / 2.0;
        if self.loading {
            let muted = ctx.colour(t::TEXT_MUTED, s);
            ctx.fill(Rect::new(0.0, mid - 0.5, size.w, 1.0), muted);
            return;
        }
        let n = self.peaks.len();
        if n > 0 {
            let bw = size.w / n as f32;
            for (i, p) in self.peaks.iter().enumerate() {
                let h = (p * (size.h - 2.0)).max(1.0);
                ctx.fill(Rect::new(i as f32 * bw, mid - h / 2.0, bw.max(1.0), h), ink);
            }
        }
        if let Some(p) = self.progress {
            let x = (p as f32 * size.w).clamp(0.0, size.w - 1.0);
            ctx.fill(
                Rect::new(x, 0.0, 1.5, size.h),
                ctx.colour(t::TEXT_BRIGHT, s),
            );
        }
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Slider
    }
}

pub struct AuditionBar {
    row: WidgetId,
    play: WidgetId,
    stop: WidgetId,
    wave: WidgetId,
    name: WidgetId,
}

fn fixed(w: f32, h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl AuditionBar {
    /// The bar as a row in `parent`.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        let row = ui.add_child_styled(
            parent,
            Container::new().clipped(),
            Style {
                align_items: AlignItems::CENTER,
                gap: zonus_ui::taffy::Size {
                    width: length(6.0),
                    height: length(0.0),
                },
                padding: zonus_ui::taffy::Rect::length(4.0),
                flex_shrink: 0.0,
                ..grow_row(Some(40.0))
            },
        )?;
        let play = ui.add_child_styled(
            row,
            Button::new("\u{25b6}")
                .compact()
                .with_tooltip("Preview the selected item (monitor only)"),
            fixed(28.0, 24.0),
        )?;
        let stop = ui.add_child_styled(
            row,
            Button::new("\u{25a0}")
                .compact()
                .with_tooltip("Stop the preview"),
            fixed(28.0, 24.0),
        )?;
        // Stretched to the row's height: the row centres its buttons, and a centred column is only
        // as tall as its content -- which left the waveform 0 px high, neither drawn nor pressable.
        let col = ui.add_child_styled(
            row,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                align_self: Some(AlignSelf::STRETCH),
                ..grow()
            },
        )?;
        let name =
            ui.add_child_styled(col, Label::new("").with_token(t::SMALL), fixed(0.0, 12.0))?;
        ui.set_style(
            name,
            Style {
                size: zonus_ui::taffy::Size {
                    width: auto(),
                    height: length(12.0),
                },
                ..Style::DEFAULT
            },
        );
        let wave = ui.add_child_styled(col, Wave::default(), grow())?;
        Some(Self {
            row,
            play,
            stop,
            wave,
            name,
        })
    }

    /// The waveform, where a press seeks.
    pub fn wave(&self) -> WidgetId {
        self.wave
    }

    /// The row, to hide on the tab with no audio.
    pub fn row(&self) -> WidgetId {
        self.row
    }

    /// A file loading: its name, the sweep until its waveform comes, the playhead at its start.
    pub fn loading(&self, ui: &mut Ui, name: &str) {
        let name = name.to_string();
        ui.with_widget::<Label, _>(self.name, |l, ctx| l.set_text(ctx, name));
        ui.with_widget::<Wave, _>(self.wave, |w, ctx: &mut WidgetCtx| {
            w.loading = true;
            w.peaks.clear();
            w.progress = Some(0.0);
            ctx.request_paint();
        });
    }

    /// A file chosen, not playing: its name and its waveform at once, the playhead at its start.
    pub fn show_file(&self, ui: &mut Ui, name: &str, peaks: Vec<f32>) {
        let name = name.to_string();
        ui.with_widget::<Label, _>(self.name, |l, ctx| l.set_text(ctx, name));
        ui.with_widget::<Wave, _>(self.wave, |w, ctx| {
            w.loading = false;
            w.peaks = peaks;
            w.progress = Some(0.0);
            ctx.request_paint();
        });
    }

    pub fn set_waveform(&self, ui: &mut Ui, peaks: Vec<f32>) {
        ui.with_widget::<Wave, _>(self.wave, |w, ctx| {
            w.loading = false;
            w.peaks = peaks;
            ctx.request_paint();
        });
    }

    /// The waveform shown now: its peaks, empty while none is (loading, or none could be read).
    pub fn waveform(&self, ui: &mut Ui) -> Vec<f32> {
        ui.with_widget::<Wave, _>(self.wave, |w, _| w.peaks.clone())
            .unwrap_or_default()
    }

    /// Where the playhead is drawn, 0..1; none when it is not.
    pub fn progress(&self, ui: &mut Ui) -> Option<f64> {
        ui.with_widget::<Wave, _>(self.wave, |w, _| w.progress).flatten()
    }

    /// The playhead, 0..1; none when stopped.
    pub fn set_progress(&self, ui: &mut Ui, progress: Option<f64>) {
        ui.with_widget::<Wave, _>(self.wave, |w, ctx| {
            if w.progress != progress {
                w.progress = progress;
                ctx.request_paint();
            }
        });
    }

    pub fn on_action(&self, action: &Action) -> Option<AuditionAction> {
        if let Some(a) = action.get::<AuditionAction>() {
            return (action.source == self.wave).then(|| a.clone());
        }
        if action.get::<ButtonAction>().is_some() {
            if action.source == self.play {
                return Some(AuditionAction::Play);
            }
            if action.source == self.stop {
                return Some(AuditionAction::Stop);
            }
        }
        None
    }
}
