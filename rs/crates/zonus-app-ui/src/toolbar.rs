//! A toolbar strip: its commands as buttons, its separators and spacers, and its live controls:
//! the readouts the app feeds (`ShellView::set_readouts`), each showing its idle value until then.

use zonus_app_core::command_surfaces::DisplayMode;
use zonus_app_core::commands::CommandId;
use zonus_app_core::shell_model::ToolbarEntry;
use zonus_ui::taffy::{self, prelude::*};
use zonus_ui::{Button, Container, Label, Ui, WidgetId, tokens};

use crate::icons::IconStore;

pub(crate) fn row_style(height: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: taffy::Size {
            width: length(4.0),
            height: length(0.0),
        },
        padding: taffy::Rect {
            left: length(6.0),
            right: length(6.0),
            top: length(0.0),
            bottom: length(0.0),
        },
        size: taffy::Size {
            width: auto(),
            height: length(height),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// A standing toolbar's strip: a column as wide as the bar is thick (C++ `ToolbarStrip::resized`
/// when vertical), at least as long as it is wide, so the dock reads its thickness off its short
/// side even with nothing in it.
pub(crate) fn column_style(thickness: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::CENTER,
        gap: taffy::Size {
            width: length(0.0),
            height: length(4.0),
        },
        padding: taffy::Rect {
            left: length(0.0),
            right: length(0.0),
            top: length(6.0),
            bottom: length(6.0),
        },
        size: taffy::Size {
            width: length(thickness),
            height: auto(),
        },
        min_size: taffy::Size {
            width: auto(),
            height: length(thickness),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// The toolbars standing in the layout's windows (zonus-ui's `DockNode::standing_bars`, the dock's
/// own rule): their panel ids.
pub(crate) fn standing_toolbars(model: &zonus_app_core::shell_model::ShellModel) -> Vec<String> {
    let is_bar = |p: &str| model.panel_info(p).is_some_and(|i| i.bar);
    (model.layout.windows.iter())
        .flat_map(|w| crate::convert::ui_tree(&w.root).standing_bars(&is_bar))
        .collect()
}

fn fixed(w: f32, h: f32) -> Style {
    Style {
        size: taffy::Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn tall(h: f32) -> Style {
    Style {
        size: taffy::Size {
            width: auto(),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// The face a command's toolbar button takes while its command is on (C++ `commandOnColour`): the
/// transport's colours -- record red, play green, punch, the metronome, loop -- and the accent for
/// any other, so the bar reads as the transport at a glance.
pub fn command_on_token(id: CommandId) -> &'static str {
    use crate::theme::tokens as t;
    use zonus_app_core::commands as c;
    match id {
        c::TRANSPORT_RECORD => t::RECORD,
        c::TRANSPORT_PLAY_STOP => t::TRANSPORT_PLAY,
        c::TOGGLE_PUNCH | c::SET_PUNCH_IN | c::SET_PUNCH_OUT => t::PUNCH,
        c::TOGGLE_METRONOME => t::METRO,
        c::TOGGLE_LOOP => t::LOOP,
        _ => t::ACCENT,
    }
}

/// What a written live control shows before the app feeds it: its idle reading.
pub fn widget_stand_in(id: &str) -> &'static str {
    match id {
        "transport.position" => "001:1:000",
        "transport.tempo" => "120.00 BPM",
        "transport.latency" => "-- ms",
        "transport.cpu" => "CPU --",
        _ => "?",
    }
}

/// A written live control's room: its longest reading, so the bar does not move as the numbers
/// change, and where in that room it sits (C++ `ReadoutWidget`'s justification). The digits are
/// tabular, every one as wide as every other, so the text inside does not move either.
fn readout_room(id: &str) -> Option<(&'static str, JustifyContent)> {
    Some(match id {
        "transport.position" => ("0000:0:000  |  00:00.000", JustifyContent::START),
        "transport.tempo" => ("000.0 BPM", JustifyContent::CENTER),
        "transport.latency" => ("Lat in 000.0 / out 000.0 ms", JustifyContent::END),
        "transport.cpu" => ("CPU 000%", JustifyContent::END),
        _ => return None,
    })
}

/// The drawn controls' extent along the bar at a nominal 28 px thickness (the C++ registry's),
/// scaled with the bar.
fn drawn_extent(id: &str) -> Option<f32> {
    match id {
        "transport.beat" => Some(96.0),
        "transport.meterIn" | "transport.meterOut" => Some(32.0),
        _ => None,
    }
}

/// A fixed room `w` wide holding one child where `justify` puts it, centred across the bar.
fn room(w: f32, h: f32, justify: JustifyContent) -> Style {
    Style {
        display: Display::Flex,
        justify_content: justify,
        align_items: AlignItems::CENTER,
        ..fixed(w, h)
    }
}

/// The icon a button wearing Play is drawn with while the transport rolls (C++ `shownKey`).
pub const PAUSE_ICON: &str = "svg:pause";
const PLAY_ICON: &str = "svg:play";

/// The strip's items into `strip` (a flex row, or a column when `vertical`); each command button
/// is recorded with its command, each live control with its widget id, and each button drawn with
/// the Play icon -- the one icon that follows its command's state -- in `plays`.
///
/// **A standing toolbar shows icons only**, whatever its display mode (C++ `ToolbarStrip`): text
/// turned on its side cannot be read and text left upright makes the bar as wide as its longest
/// label. Every item is a square of the bar's control size; the name stays on the tooltip and for
/// assistive technology.
#[allow(clippy::too_many_arguments)]
pub fn build_items(
    ui: &mut Ui,
    icons: &mut IconStore,
    strip: WidgetId,
    entries: &[ToolbarEntry],
    height: f32,
    vertical: bool,
    buttons: &mut Vec<(WidgetId, CommandId)>,
    readouts: &mut Vec<(WidgetId, String)>,
    plays: &mut Vec<WidgetId>,
) {
    let control = height - 6.0;
    let square = fixed(control, control);
    // The icons follow the bar's thickness (C++ draws a toolbar glyph from its button's height):
    // 16 px on the default 28 px bar, the same 3 px margin either side of it on any other.
    let icon_px = (control - 6.0).max(8.0);
    for e in entries {
        match e {
            ToolbarEntry::Command {
                id,
                label,
                tooltip,
                key,
                icon,
                display,
            } => {
                let tooltip = match key {
                    Some(k) => format!("{tooltip} ({})", crate::convert::key_text(k)),
                    None => tooltip.clone(),
                };
                // A command without an icon shows its label, whatever the toolbar's mode.
                let image = match display {
                    DisplayMode::Text => None,
                    _ => icon.as_deref().and_then(|k| icons.image(ui, k)),
                };
                let mut b = Button::new(label.clone()).with_tooltip(tooltip).flat();
                if let Some(img) = image {
                    b = b.with_icon(img).with_icon_size(icon_px);
                    if *display == DisplayMode::Icon || vertical {
                        b = b.icon_only();
                    }
                }
                let style = if vertical {
                    square.clone()
                } else {
                    tall(control)
                };
                if let Some(w) = ui.add_child_styled(strip, b, style) {
                    buttons.push((w, *id));
                    if image.is_some() && icon.as_deref() == Some(PLAY_ICON) {
                        plays.push(w);
                    }
                }
            }
            ToolbarEntry::Separator => {
                // Across a column, down a row.
                let (w, h) = if vertical {
                    (control - 4.0, 1.0)
                } else {
                    (1.0, control - 4.0)
                };
                ui.add_child_styled(
                    strip,
                    Container::with_background(tokens::DOCK_DIVIDER),
                    fixed(w, h),
                );
            }
            ToolbarEntry::Spacer => {
                let grow = Style {
                    flex_grow: 1.0,
                    ..Style::DEFAULT
                };
                ui.add_child_styled(strip, Container::new(), grow);
            }
            ToolbarEntry::Widget(w) => {
                let id = w.as_str();
                let drawn = match id {
                    // The beat indicator scales along the bar with it (the C++ registry's
                    // extent at 28 px); a square in a standing bar.
                    "transport.beat" => Some(ui.add_child_styled(
                        strip,
                        crate::toolbar_widgets::BeatIndicator::default(),
                        if vertical {
                            square.clone()
                        } else {
                            fixed(drawn_extent(id).unwrap_or(96.0) * height / 28.0, control)
                        },
                    )),
                    "transport.meterIn" | "transport.meterOut" => {
                        let caption = if id == "transport.meterIn" {
                            "IN"
                        } else {
                            "OUT"
                        };
                        // A meter keeps its extent along the bar and takes the bar's thickness
                        // across it: a taller bar makes its bars longer, not wider; standing, it
                        // is turned and grows in width (the person's rule, 2026-10-26).
                        let extent = drawn_extent(id).unwrap_or(32.0);
                        Some(ui.add_child_styled(
                            strip,
                            crate::toolbar_widgets::ToolbarMeter::new(caption).standing(vertical),
                            if vertical {
                                fixed(control, extent)
                            } else {
                                fixed(extent, control)
                            },
                        ))
                    }
                    _ => None,
                };
                if let Some(made) = drawn {
                    if let Some(made) = made {
                        readouts.push((made, w.clone()));
                    }
                    continue;
                }
                // Written: in a room as wide as its widest reading.
                let (widest, justify) = readout_room(id).unwrap_or(("?", JustifyContent::START));
                let style = zonus_ui::TextStyle {
                    tabular_figures: true,
                    ..ui.theme()
                        .text(tokens::TEXT_BODY, zonus_ui::WidgetState::default())
                };
                let w_room = ui.text_layout(widest, &style, None).width().ceil() + 8.0;
                // A reading in a standing bar keeps a square's room: cut, as C++ cut it.
                let style = if vertical {
                    room(control, control, JustifyContent::CENTER)
                } else {
                    room(w_room, control, justify)
                };
                let command = zonus_app_core::toolbar_page::widget_command(id);
                let holder = match command {
                    Some(_) => {
                        ui.add_child_styled(strip, crate::toolbar_widgets::ClickableRoom, style)
                    }
                    None => ui.add_child_styled(strip, Container::new(), style),
                };
                let Some(holder) = holder else {
                    continue;
                };
                if let Some(c) = command {
                    buttons.push((holder, c));
                }
                if let Some(l) = ui.add_child(holder, Label::new(widget_stand_in(id)).tabular()) {
                    readouts.push((l, w.clone()));
                }
            }
        }
    }
}
