//! The toolbar icons: the bundled SVGs (Lucide and ours, embedded at build time) and the ones the
//! user imported (an "ext:" key: an SVG or a PNG in the settings folder's `icons/`, drawn with its
//! own colours), as toolkit images, each registered once.

use std::collections::HashMap;
use std::rc::Rc;

use zonus_ui::{ImageId, ImageSource, Raster, Ui, Vector};

mod data {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}

/// The SVG of bundled icon `name`.
pub fn bundled(name: &str) -> Option<&'static [u8]> {
    data::BUNDLED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, b)| *b)
}

/// Every bundled icon's key, for an icon picker.
pub fn bundled_keys() -> Vec<String> {
    data::BUNDLED
        .iter()
        .map(|(n, _)| format!("svg:{n}"))
        .collect()
}

thread_local! {
    /// Where the user's imported icons are (the settings folder's `icons/`), set at start; None in
    /// a test with no settings folder. Per thread: every icon is drawn on the UI thread, and tests
    /// running side by side each have their own.
    static EXTERNAL: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The folder `"ext:"` keys name files in, for icons drawn on this thread.
pub fn set_external_folder(folder: Option<std::path::PathBuf>) {
    EXTERNAL.with(|e| *e.borrow_mut() = folder);
}

/// An imported icon read from its file: an SVG, or a PNG drawn with its own colours.
fn external(key: &str) -> Option<ImageSource> {
    let folder = EXTERNAL.with(|e| e.borrow().clone())?;
    let path = zonus_app_core::external_icons::file_for_key(&folder, key)?;
    let bytes = std::fs::read(&path).ok()?;
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "svg" => Vector::from_svg(&bytes).ok().map(Into::into),
        "png" => Raster::from_png(&bytes).ok().map(Into::into),
        _ => None,
    }
}

#[derive(Default)]
pub struct IconStore {
    images: HashMap<String, Option<ImageId>>,
}

impl IconStore {
    /// The image of icon `key`, registered with the toolkit the first time it is asked for; None for
    /// a key with no bundled SVG (or one that does not parse).
    pub fn image(&mut self, ui: &mut Ui, key: &str) -> Option<ImageId> {
        if let Some(&id) = self.images.get(key) {
            return id;
        }
        let id = match key.strip_prefix("svg:") {
            Some(name) => bundled(name)
                .and_then(|svg| Vector::from_svg(svg).ok())
                .map(|v| ui.add_image(v)),
            // The user's own image keeps its colours wherever it is drawn as an icon.
            None => external(key).map(|i| {
                let id = ui.add_image(i);
                ui.set_image_keeps_colours(id, true);
                id
            }),
        };
        self.images.insert(key.to_string(), id);
        id
    }
}

/// Each command's icon, registered once, for the menus to draw beside its name: a menu row whose
/// id is a command shows the icon its toolbar button shows. And the fade shapes' curves, rising
/// and falling, for the rows that offer a shape.
#[derive(Clone, Debug, Default)]
pub struct MenuIcons {
    commands: Rc<HashMap<u32, ImageId>>,
    curves: Rc<HashMap<(u8, bool), ImageId>>,
}

impl MenuIcons {
    /// The icons of every command that has one, as the user's icon map says.
    pub fn build(
        ui: &mut Ui,
        store: &mut IconStore,
        map: &zonus_app_core::command_icons::CommandIconMap,
    ) -> Self {
        let commands = zonus_app_core::command_icons::icon_commands(map)
            .into_iter()
            .filter_map(|(id, key)| Some((id.0, store.image(ui, &key)?)))
            .collect();
        let shapes = zonus_app_core::clip_menu::FADE_SHAPES.len() as u8;
        let curves = (0..shapes)
            .flat_map(|s| [(s, true), (s, false)])
            .filter_map(|(s, rising)| {
                let svg = curve_svg(s, rising);
                let image = Vector::from_svg(svg.as_bytes()).ok()?;
                Some(((s, rising), ui.add_image(image)))
            })
            .collect();
        Self {
            commands: Rc::new(commands),
            curves: Rc::new(curves),
        }
    }

    /// A fade shape's curve (C++ `makeCurveIcon`), tinted as its row's label is.
    pub fn curve(&self, shape: u8, rising: bool) -> Option<ImageId> {
        self.curves.get(&(shape, rising)).copied()
    }

    pub fn get(&self, id: u32) -> Option<ImageId> {
        self.commands.get(&id).copied()
    }
}

/// A fade shape's curve as a 24 x 16 icon: a 1.5 px line through 17 points of its gain, as C++
/// `makeCurveIcon` draws it; black, so the menu tints it with the row's text colour.
fn curve_svg(shape: u8, rising: bool) -> String {
    let (w, h) = (24.0_f32, 16.0_f32);
    let points: Vec<String> = zonus_app_core::clip_menu::curve_points(shape, rising, 16)
        .into_iter()
        .map(|(u, g)| format!("{:.2},{:.2}", u * w, h - g * h))
        .collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"16\" \
         viewBox=\"-1 -1 26 18\"><polyline points=\"{}\" fill=\"none\" stroke=\"#000\" \
         stroke-width=\"1.5\" stroke-linejoin=\"round\"/></svg>",
        points.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fade_shapes_curve_is_an_svg_the_toolkit_reads() {
        for shape in 0..zonus_app_core::clip_menu::FADE_SHAPES.len() as u8 {
            for rising in [true, false] {
                let svg = curve_svg(shape, rising);
                assert!(
                    Vector::from_svg(svg.as_bytes()).is_ok(),
                    "shape {shape} rising {rising}: {svg}"
                );
            }
        }
    }
}
