//! A dock tab's menu (C++ `DockAreaComponent::showTabMenu`) shown at the click.

use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::{Dock, Placement, Point, Rect, Ui};

use crate::shell_view::ShellView;

impl ShellView {
    /// `rows` opened at `at` (the click, in the window's coordinates) over this window's dock; the
    /// choice comes back through `on_action` as `ShellEvent::TabMenu`.
    pub fn show_tab_menu(&self, ui: &mut Ui, rows: &[MenuRow], at: Point) {
        let menu = crate::context_menu::menu_of(rows, &Default::default());
        let origin = ui.rect(self.dock).map_or(Point::ZERO, |r| r.origin());
        ui.with_widget::<Dock, _>(self.dock, |_, ctx| {
            let local = Point::new(at.x - origin.x, at.y - origin.y);
            ctx.show_menu(menu, Rect::new(local.x, local.y, 0.0, 0.0), Placement::At);
        });
    }
}
