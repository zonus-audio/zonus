//! The spectrograms' pictures as registered images: the lanes strip draws an image by its id, and
//! the toolkit registers images on the `Ui`, not in a paint. A picture already shown is kept with
//! its id, so a scene that leaves a spectrogram as it was uploads nothing; one no longer shown is
//! let go.

use std::collections::HashMap;

use zonus_app_core::arrangement::LanesScene;
use zonus_app_core::waveform::Picture;
use zonus_ui::{ImageId, Raster, Ui};

/// Which waveform of a scene: its clip's index, and the comp part (or [`OWN`]).
pub(crate) type PictureKey = (usize, usize);

/// The clip's own waveform rather than a comp part.
pub(crate) const OWN: usize = usize::MAX;

/// The slot of the ghost aimed at the scene's `k`th folder: after the scene's blocks and the slot
/// of the take-to-track ghost, whether or not that one is shown.
pub(crate) fn fold_ghost_slot(scene: &LanesScene, k: usize) -> usize {
    scene.clips.len() + 1 + k
}

/// Every block a scene draws a waveform for, with its slot: the clips, the take-to-track ghost,
/// and the ghost aimed at each folder.
fn slots(
    scene: &LanesScene,
) -> impl Iterator<Item = (usize, &zonus_app_core::arrangement::ClipBox)> {
    let n = scene.clips.len();
    let folds = (scene.folds.iter().enumerate())
        .filter_map(move |(k, f)| f.ghost.as_ref().map(|g| (fold_ghost_slot(scene, k), g)));
    (scene.clips.iter().enumerate())
        .chain(scene.track_ghost.iter().map(move |g| (n, g)))
        .chain(folds)
}

#[derive(Default)]
pub(crate) struct SpectroImages {
    shown: Vec<(Picture, f32, ImageId)>,
}

impl SpectroImages {
    /// The image of every spectrogram in `scene`, registering the ones not shown before.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui,
        scene: &LanesScene,
    ) -> HashMap<PictureKey, ImageId> {
        let mut was = std::mem::take(&mut self.shown);
        let mut ids = HashMap::new();
        // The drop previews have the slots after the ordinary scene blocks (`slots`).
        for (i, c) in slots(scene) {
            let own = c.wave.iter().map(|w| (OWN, w));
            let parts = c.comp.iter().flat_map(|b| b.parts.iter().enumerate());
            for (part, w) in own.chain(parts) {
                let Some((p, _)) = &w.picture else { continue };
                let id = match was
                    .iter()
                    .position(|(q, opacity, _)| q == p && *opacity == c.opacity)
                {
                    Some(k) => was.swap_remove(k).2,
                    None => {
                        let mut rgba = p.rgba.clone();
                        if c.opacity != 1.0 {
                            for alpha in rgba.iter_mut().skip(3).step_by(4) {
                                *alpha = (f32::from(*alpha) * c.opacity).round() as u8;
                            }
                        }
                        let Ok(r) = Raster::from_rgba(p.width, p.height, rgba) else {
                            continue;
                        };
                        ui.add_image(r)
                    }
                };
                self.shown.push((p.clone(), c.opacity, id));
                ids.insert((i, part), id);
            }
        }
        for (_, _, id) in was {
            ui.remove_image(id);
        }
        ids
    }
}
