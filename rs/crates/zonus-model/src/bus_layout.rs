//! The portable half of an audio bus (`model/BusLayout.h`): its name and width, as a project
//! carries them. The physical binding is per machine and joined to this by name.

use zonus_box::{Object, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalBus {
    pub name: String,
    /// 1 = mono, 2 = stereo, more = a multichannel bus.
    pub width: i32,
}

/// `width` is the field; `stereo` rides beside it so an older build reads every mono and stereo bus.
pub fn bus_layout_to_value(busses: &[LogicalBus]) -> Value {
    busses
        .iter()
        .map(|b| {
            Object::new()
                .with("name", b.name.as_str())
                .with("width", b.width.max(1))
                .with("stereo", b.width >= 2)
                .into()
        })
        .collect()
}

/// A project saved before busses had a width said only mono or stereo; nameless busses are dropped.
pub fn bus_layout_from_value(v: &Value) -> Vec<LogicalBus> {
    v.as_array()
        .unwrap_or(&[])
        .iter()
        .map(|b| LogicalBus {
            name: b.get("name").to_text(),
            width: if b.has_property("width") {
                b.get("width").to_int().max(1)
            } else if b.get("stereo").to_bool() {
                2
            } else {
                1
            },
        })
        .filter(|b| !b.name.is_empty())
        .collect()
}
