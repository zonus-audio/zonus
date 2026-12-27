//! A context menu's rows (`zonus-app-core::menu_rows::MenuRow`, data the app's logic builds) as the
//! toolkit's `Menu`.

use zonus_app_core::menu_rows::{MenuRow, RowDecor};

use crate::colours::from_argb;
use crate::icons::MenuIcons;
use zonus_ui::{Action, Menu, MenuAction, MenuCommand, Placement, Point, Rect, WidgetCtx};

/// The id a header row carries: disabled, never chosen.
const HEADER_ID: u32 = 0xFFFF_FFF0;

pub fn menu_of(rows: &[MenuRow], icons: &MenuIcons) -> Menu {
    append_rows(Menu::new(), rows, icons)
}

/// `rows` added to the end of `m` (a menu bar's section made at render time).
pub fn append_rows(mut m: Menu, rows: &[MenuRow], icons: &MenuIcons) -> Menu {
    for r in rows {
        m = match r {
            MenuRow::Item {
                id,
                label,
                enabled,
                checked,
                decor,
            } => {
                let mut c = MenuCommand::new(*id, label.clone()).enabled(*enabled);
                if let Some(on) = checked {
                    c = c.checked(*on);
                }
                // A colour shows itself; a command, its toolbar icon.
                c = match (decor, icons.get(*id)) {
                    (Some(RowDecor::Swatch(argb)), _) => c.swatch(from_argb(*argb)),
                    (Some(RowDecor::Curve { shape, rising }), _) => {
                        match icons.curve(*shape, *rising) {
                            Some(icon) => c.icon(icon),
                            None => c,
                        }
                    }
                    (None, Some(icon)) => c.icon(icon),
                    (None, None) => c,
                };
                m.command(c)
            }
            MenuRow::Header(label) => {
                m.command(MenuCommand::new(HEADER_ID, label.clone()).disabled())
            }
            MenuRow::Separator => m.separator(),
            MenuRow::Submenu { title, rows } => m.submenu(title.clone(), menu_of(rows, icons)),
        };
    }
    m
}

/// Opens the menu `rows` at the widget's point `at`; the choice comes back to its
/// `on_child_action` (`chosen`).
pub fn show(ctx: &mut WidgetCtx, rows: &[MenuRow], at: Point, icons: &MenuIcons) {
    ctx.show_menu(
        menu_of(rows, icons),
        Rect::new(at.x, at.y, 0.0, 0.0),
        Placement::At,
    );
}

/// The id a menu opened by `show` chose, if `action` is that.
pub fn chosen(action: &Action) -> Option<u32> {
    action.get::<MenuAction>().map(|MenuAction::Chosen(id)| *id)
}
