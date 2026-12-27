//! The mixer's mini graphs as images (C++ `MixerView::miniViews`): one per device at the size it is
//! shown, kept while what it was drawn from is unchanged, drawn again every time for a device whose
//! picture is live, and let go when no longer shown. The pixels are the app's to fetch from the
//! engine; the images are the toolkit's, so the cache is the view's.

use zonus_app_core::arrangement::Uuid;
use zonus_ui::{ImageId, Raster, Ui};

/// A picture the mixer wants: its device, its size, what it is drawn from, and whether it moves
/// with the audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiniWant {
    pub device: Uuid,
    pub size: (i32, i32),
    pub fingerprint: u64,
    pub live: bool,
}

struct MiniImage {
    device: Uuid,
    size: (i32, i32),
    fingerprint: u64,
    image: ImageId,
}

#[derive(Default)]
pub struct MiniCache {
    images: Vec<MiniImage>,
}

impl MiniCache {
    /// The images for `wants`: kept, or drawn by `render` (straight-alpha R, G, B, A, w * h * 4
    /// bytes; None when the device drew nothing). Images no longer wanted are removed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        wants: &[MiniWant],
        render: &mut dyn FnMut(Uuid, u32, u32) -> Option<Vec<u8>>,
    ) -> Vec<(Uuid, ImageId)> {
        let mut keep: Vec<MiniImage> = Vec::new();
        let mut out = Vec::new();
        for w in wants {
            let (width, height) = w.size;
            if width <= 0 || height <= 0 {
                continue;
            }
            let cached = self
                .images
                .iter()
                .position(|m| m.device == w.device && m.size == w.size);
            let fresh = cached.filter(|i| !w.live && self.images[*i].fingerprint == w.fingerprint);
            if let Some(i) = fresh {
                let m = self.images.swap_remove(i);
                out.push((w.device, m.image));
                keep.push(m);
                continue;
            }
            if let Some(i) = cached {
                ui.remove_image(self.images.swap_remove(i).image);
            }
            let raster = render(w.device, width as u32, height as u32)
                .and_then(|px| Raster::from_rgba(width as u32, height as u32, px).ok());
            if let Some(raster) = raster {
                let image = ui.add_image(raster);
                out.push((w.device, image));
                keep.push(MiniImage {
                    device: w.device,
                    size: w.size,
                    fingerprint: w.fingerprint,
                    image,
                });
            }
        }
        for gone in std::mem::replace(&mut self.images, keep) {
            ui.remove_image(gone.image);
        }
        out
    }

    /// The devices with a picture now.
    pub fn devices(&self) -> Vec<Uuid> {
        self.images.iter().map(|m| m.device).collect()
    }
}
