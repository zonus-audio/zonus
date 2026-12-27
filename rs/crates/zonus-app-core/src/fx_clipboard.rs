//! A block copied (C++ `FxChainPanel::FxClipboard`, `copySelectedBlock`, `pasteBlock` and the copy
//! drop): a built-in device by its registry id, with its running instance's whole state and the
//! block's mix, made again where it is dropped or pasted, one undo step. A hosted plug-in is not
//! copied: only what the device library made can be made again from an id.

use zonus_box::Uuid;
use zonus_model::project::{FxPlacement, Project};
use zonus_model::schema::key;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxClipboard {
    pub device_id: String,
    pub state: Vec<u8>,
    pub mix: f32,
}

impl FxClipboard {
    /// `device` as it runs now; None for a hosted plug-in, a stand-in or a device not running.
    pub fn of(project: &Project, device: Uuid) -> Option<Self> {
        let b = project.graph().get_box(device)?;
        let device_id = b.get(key::DEVICE_ID).to_text();
        if device_id.is_empty() {
            return None;
        }
        let mix = b.get(key::MIX);
        let mix = if mix.is_void() {
            1.0
        } else {
            mix.to_double() as f32
        };
        let state = project.device_whole_state(device)?;
        Some(Self {
            device_id,
            state,
            mix,
        })
    }

    /// Made on `track` against `anchor` with `placement` (nil: appended to `tree`), one undo step.
    pub fn place(
        &self,
        project: &mut Project,
        track: Uuid,
        anchor: Uuid,
        placement: FxPlacement,
        tree: Uuid,
    ) -> Uuid {
        project.add_effect_with_state_at(
            track,
            &self.device_id,
            &self.state,
            self.mix,
            anchor,
            placement,
            tree,
        )
    }
}
