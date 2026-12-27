//! A playing Zonus device's own miniature, for the mixer's insert column (C++
//! `DeviceLibrary::hasMiniView`, `miniView`, `miniViewIsLive`, `miniViewHandleAt`,
//! `miniViewDragTo`): the device draws it into pixels, says which handle is under the mouse and what
//! dragging it sets; the app writes those values as parameter edits, so undo, automation and the
//! file see them. Only Zonus devices have one (the `eu.zonus.mini-view/1` extension);
//! any other plug-in, a stand-in, a device that is not playing, or sets a rebuild or the GUI holds
//! answer false, None or nothing. Message thread, as the extension is.

use zonus_box::Uuid;
use zonus_plugin_api::zonus::{MINI_VIEW_BYTES_PER_PIXEL, ZonusDevice};

use crate::device_adapters::RunningDevices;

impl RunningDevices {
    /// `f` on the Zonus extension of the playing device of the box `device`, when it draws a
    /// miniature.
    fn mini<R>(
        &self,
        device: Uuid,
        f: impl FnOnce(&mut dyn ZonusDevice) -> Option<R>,
    ) -> Option<R> {
        self.with_id(device, |d| {
            let z = d.instance_mut()?.zonus()?;
            if z.has_mini_view() { f(z) } else { None }
        })
    }

    /// Whether the device draws a miniature.
    pub fn has_mini_view(&self, device: Uuid) -> bool {
        self.mini(device, |_| Some(())).is_some()
    }

    /// Whether its miniature moves with the audio (redraw on the meter tick) rather than only with
    /// its parameters (cache it).
    pub fn mini_view_is_live(&self, device: Uuid) -> bool {
        self.mini(device, |z| Some(z.mini_view_is_live()))
            .unwrap_or(false)
    }

    /// The miniature drawn at `width` x `height` over `background_argb`: `width * height * 4`
    /// bytes, rows top first with no padding, each pixel **B, G, R, A** with straight alpha, as the
    /// extension writes it. None when it has none, the size is empty or it drew nothing.
    pub fn render_mini_view(
        &self,
        device: Uuid,
        width: u32,
        height: u32,
        background_argb: u32,
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let stride = width as usize * MINI_VIEW_BYTES_PER_PIXEL;
        let mut pixels = vec![0u8; stride * height as usize];
        self.mini(device, |z| {
            z.render_mini_view(&mut pixels, width, height, stride, background_argb)
                .then_some(())
        })?;
        Some(pixels)
    }

    /// The draggable handle at (x, y) of the miniature at `width` x `height`, if any. Its number is
    /// the device's own: hand it back to `mini_view_drag_to` for the whole drag.
    pub fn mini_view_handle_at(
        &self,
        device: Uuid,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Option<u32> {
        self.mini(device, |z| z.mini_view_handle_at(width, height, x, y))
    }

    /// What dragging `handle` to (x, y) sets: the device's parameter keys and plain values, already
    /// clamped. Nothing is written; the app commits them.
    pub fn mini_view_drag_to(
        &self,
        device: Uuid,
        handle: u32,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Vec<(String, f64)> {
        self.mini(device, |z| {
            Some(z.mini_view_drag_to(handle, width, height, x, y))
        })
        .unwrap_or_default()
    }
}
