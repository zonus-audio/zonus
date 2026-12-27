//! Which track feeds a device's sidechain inputs, and where in that track the feed is taken (the
//! C++ `SidechainPicker.h` and `DeviceEditor`'s sidechain row), as menu rows the FX views show (lane
//! G: the device window's header, an FX block's menu). A device knows it HAS a sidechain input,
//! never which track feeds it: that is the project's, one source and tap per input, keyed by the
//! input's index on the device box.
//!
//! The device's own track is never offered: the engine ignores a track feeding a device on itself
//! (that is just the internal detector), so offering it would be offering a no-op.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::menu_rows::{MenuRow, ticked};
use crate::send_list::tap_label;

const BASE: u32 = 0xF320_0000;
/// Ids a block per input: 0 none, 1 + n the project's track n, `TAP_OFFSET + tap` a tap.
const INPUT_BLOCK: u32 = 0x1000;
const TAP_OFFSET: u32 = 0x0F00;

/// One sidechain input of a running device: the name it gives it ("Band 3"; empty: a plain
/// number) and whether it is switched on (in use) -- from the device's sidechain extension.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidechainInput {
    pub name: String,
    pub in_use: bool,
}

/// Whether `id` is one of these menus' items.
pub fn is_sidechain_item(id: u32) -> bool {
    (BASE..BASE + 0x0010_0000).contains(&id)
}

/// Whether a device with these inputs takes a sidechain feed at all.
pub fn has_sidechain(inputs: &[SidechainInput]) -> bool {
    !inputs.is_empty()
}

fn track_name(p: &Project, t: Uuid) -> String {
    p.track_name(t)
}

/// One input's rows: None and every other track, the source ticked; then its tap, in signal order
/// (pre-FX, pre-fader, post), pre-fader the default.
fn input_rows(p: &Project, owner: Uuid, device: Uuid, input: usize) -> Vec<MenuRow> {
    let base = BASE + input as u32 * INPUT_BLOCK;
    let source = p.device_sidechain_source(device, input as i32);
    let tap = p.device_sidechain_tap(device, input as i32);
    let mut rows = vec![ticked(base, "None", source.is_nil())];
    for (i, t) in p.tracks().into_iter().enumerate() {
        if t != owner {
            rows.push(ticked(base + 1 + i as u32, &track_name(p, t), t == source));
        }
    }
    rows.push(MenuRow::Separator);
    for k in [2, 1, 0] {
        rows.push(ticked(base + TAP_OFFSET + k as u32, tap_label(k), tap == k));
    }
    rows
}

/// The rows for `device` on `owner`'s chain: one input's directly, several as a submenu each,
/// titled by what feeds it -- "(!)" for one switched on with nothing wired, which hears silence.
pub fn menu(p: &Project, owner: Uuid, device: Uuid, inputs: &[SidechainInput]) -> Vec<MenuRow> {
    match inputs.len() {
        0 => Vec::new(),
        1 => input_rows(p, owner, device, 0),
        _ => inputs
            .iter()
            .enumerate()
            .map(|(i, input)| {
                let mut title = if input.name.is_empty() {
                    format!("Sidechain {}", i + 1)
                } else {
                    input.name.clone()
                };
                let source = p.device_sidechain_source(device, i as i32);
                if !source.is_nil() {
                    title = format!("{title} ({})", track_name(p, source));
                } else if input.in_use {
                    title.push_str(" (!)");
                }
                MenuRow::Submenu {
                    title,
                    rows: input_rows(p, owner, device, i),
                }
            })
            .collect(),
    }
}

/// A choice `id` from `menu`: the input's source or tap, the other kept, one undo step.
pub fn perform(p: &mut Project, owner: Uuid, device: Uuid, inputs: &[SidechainInput], id: u32) {
    let Some(off) = id.checked_sub(BASE).filter(|_| is_sidechain_item(id)) else {
        return;
    };
    let (input, k) = ((off / INPUT_BLOCK) as usize, off % INPUT_BLOCK);
    if input >= inputs.len() {
        return;
    }
    let i = input as i32;
    let (source, tap) = (
        p.device_sidechain_source(device, i),
        p.device_sidechain_tap(device, i),
    );
    match k {
        0 => p.set_device_sidechain_source(device, i, Uuid::nil(), tap),
        k if k >= TAP_OFFSET => {
            p.set_device_sidechain_source(device, i, source, (k - TAP_OFFSET) as i32)
        }
        k => {
            let Some(t) = p
                .tracks()
                .get(k as usize - 1)
                .copied()
                .filter(|t| *t != owner)
            else {
                return;
            };
            p.set_device_sidechain_source(device, i, t, tap);
        }
    }
}
