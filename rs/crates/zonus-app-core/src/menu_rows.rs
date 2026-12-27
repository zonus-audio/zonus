//! A context menu's rows, as data: what the app's logic offers in a menu, which the views turn
//! into the toolkit's. An item's id is a command's or one its menu owns.

/// What a row shows before its label: a colour it would set, packed ARGB (C++
/// `makeColourSwatch`), or a fade shape's curve by its stored number, rising or falling (C++
/// `makeCurveIcon`). A command's own icon is the view's to add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowDecor {
    Swatch(u32),
    Curve { shape: u8, rising: bool },
}

/// One row of a context menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuRow {
    Item {
        id: u32,
        label: String,
        enabled: bool,
        /// Some for an item that ticks.
        checked: Option<bool>,
        /// What is drawn before its label.
        decor: Option<RowDecor>,
    },
    /// A title over the rows below it, never chosen.
    Header(String),
    Separator,
    Submenu {
        title: String,
        rows: Vec<MenuRow>,
    },
}

/// An item that can be chosen.
pub fn item(id: u32, label: &str) -> MenuRow {
    MenuRow::Item {
        id,
        label: label.to_string(),
        enabled: true,
        checked: None,
        decor: None,
    }
}

/// An item, greyed when it cannot be chosen.
pub fn item_if(id: u32, label: &str, enabled: bool) -> MenuRow {
    MenuRow::Item {
        id,
        label: label.to_string(),
        enabled,
        checked: None,
        decor: None,
    }
}

/// An item that ticks.
pub fn ticked(id: u32, label: &str, on: bool) -> MenuRow {
    ticked_if(id, label, on, true)
}

/// An item that ticks, greyed when it cannot be chosen.
pub fn ticked_if(id: u32, label: &str, on: bool, enabled: bool) -> MenuRow {
    MenuRow::Item {
        id,
        label: label.to_string(),
        enabled,
        checked: Some(on),
        decor: None,
    }
}

/// A colour to choose, its swatch before the label, ticked when it is the current one.
pub fn swatch(id: u32, label: &str, argb: u32, on: bool) -> MenuRow {
    MenuRow::Item {
        id,
        label: label.to_string(),
        enabled: true,
        checked: Some(on),
        decor: Some(RowDecor::Swatch(argb)),
    }
}
