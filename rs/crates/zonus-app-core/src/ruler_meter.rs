//! The meter on the ruler (the C++ `TimeRuler::showMeterMenuForBar`, `meterLabelArea`,
//! `beginEditMeter`): a bar's double click offers the common signatures, Custom (typed at the bar
//! as "7/8") and, where that bar carries a change of its own, its removal; and a painted signature
//! is a read-out a plain click types into. One undo step each.

use zonus_model::project::Project;
use zonus_model::timeline::TimeSignature;

use crate::arrangement::Arrangement;
use crate::menu_rows::{MenuRow, item, ticked};
use crate::view_state::ViewState;

const BASE: u32 = 0xF500_0000;
/// A common signature: `COMMON[id - SIGNATURE]`.
pub const SIGNATURE: u32 = BASE + 1;
pub const CUSTOM: u32 = BASE + 1000;
pub const REMOVE: u32 = BASE + 1001;

/// The signatures offered first (`kCommonSigs`).
pub const COMMON: [(i32, i32); 10] = [
    (4, 4),
    (3, 4),
    (2, 4),
    (6, 8),
    (9, 8),
    (12, 8),
    (5, 4),
    (7, 8),
    (6, 4),
    (2, 2),
];

fn sig((numerator, denominator): (i32, i32)) -> TimeSignature {
    TimeSignature {
        numerator,
        denominator,
    }
}

/// How a signature is shown and typed.
pub fn text(s: TimeSignature) -> String {
    format!("{}/{}", s.numerator, s.denominator)
}

/// Whether an id is one of this menu's.
pub fn is_meter_item(id: u32) -> bool {
    (BASE..BASE + 0x1_0000).contains(&id)
}

/// What a choice asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterChoice {
    /// The signature set at the bar (a change there replaced).
    Set(TimeSignature),
    /// The bar's signature typed at it.
    Custom,
    /// The change at the bar removed (its point's index).
    Remove(i32),
    Nothing,
}

/// The bar under viewport x.
pub fn bar_at_x(a: &Arrangement, view: &ViewState, x: f64) -> i32 {
    let ppb = view.pixels_per_beat();
    if ppb <= 0.0 {
        return 0;
    }
    view.meter_map()
        .bar_for_beat((x + a.scroll_x).max(0.0) / ppb)
}

/// The signature in force at `bar`.
pub fn meter_of(view: &ViewState, bar: i32) -> TimeSignature {
    let m = view.meter_map();
    m.meter_at(m.bar_start_beat(bar))
}

/// The index of the change `bar` carries, past the first (bar 0's cannot go).
fn removable(view: &ViewState, bar: i32) -> Option<i32> {
    view.meter_map()
        .points()
        .iter()
        .position(|p| p.bar == bar)
        .filter(|i| *i > 0)
        .map(|i| i as i32)
}

/// The menu for `bar`.
pub fn meter_menu(view: &ViewState, bar: i32) -> Vec<MenuRow> {
    let current = meter_of(view, bar);
    let mut rows = vec![MenuRow::Header(format!("Bar {} time signature", bar + 1))];
    for (k, s) in COMMON.iter().enumerate() {
        rows.push(ticked(
            SIGNATURE + k as u32,
            &text(sig(*s)),
            sig(*s) == current,
        ));
    }
    rows.push(MenuRow::Separator);
    // Typed at the bar: no dialog, no ellipsis.
    rows.push(item(CUSTOM, "Custom"));
    if removable(view, bar).is_some() {
        rows.push(item(REMOVE, "Remove change at this bar"));
    }
    rows
}

/// What choosing `id` from `bar`'s menu asks for.
pub fn choice(view: &ViewState, bar: i32, id: u32) -> MeterChoice {
    match id {
        CUSTOM => MeterChoice::Custom,
        REMOVE => removable(view, bar).map_or(MeterChoice::Nothing, MeterChoice::Remove),
        x if (SIGNATURE..SIGNATURE + COMMON.len() as u32).contains(&x) => {
            MeterChoice::Set(sig(COMMON[(x - SIGNATURE) as usize]))
        }
        _ => MeterChoice::Nothing,
    }
}

/// A choice carried out; true when the project changed.
pub fn apply(project: &mut Project, bar: i32, c: MeterChoice) -> bool {
    match c {
        MeterChoice::Set(s) => project.add_meter_point(bar, s),
        MeterChoice::Remove(i) => project.remove_meter_point(i),
        MeterChoice::Custom | MeterChoice::Nothing => return false,
    }
    true
}

/// A signature typed at `bar`: "7/8" sets it; text that is not one changes nothing.
pub fn typed(project: &mut Project, bar: i32, text: &str) -> bool {
    match zonus_model::typed_value::time_signature(text) {
        Some(s) => {
            project.add_meter_point(bar, s);
            true
        }
        None => false,
    }
}

/// Where `bar`'s signature is painted on a ruler `height` tall, as (x, y, w, h) in the ruler's
/// pixels: at the foot of the bar line, 4 px in.
pub fn label_rect(
    a: &Arrangement,
    view: &ViewState,
    bar: i32,
    height: f32,
) -> (f32, f32, f32, f32) {
    let x = (view.meter_map().bar_start_beat(bar) * view.pixels_per_beat()).round() - a.scroll_x;
    (x as f32 + 4.0, height - 16.0, 44.0, 14.0)
}

/// The bar whose painted signature (a bar that starts or changes the meter) is at (x, y).
pub fn label_at(a: &Arrangement, view: &ViewState, x: f32, y: f32, height: f32) -> Option<i32> {
    view.meter_map()
        .points()
        .iter()
        .map(|p| p.bar)
        .find(|&bar| {
            let (lx, ly, w, h) = label_rect(a, view, bar, height);
            x >= lx && x < lx + w && y >= ly && y < ly + h
        })
}
