//! The ASIO Compatible Logo, which Steinberg's guidelines want in About Zonus and where ASIO is
//! chosen: the official artwork, unaltered and in its own colours and proportions.

use zonus_ui::{Raster, Size, Ui};

use crate::picture::Picture;

/// ASIO's name in the driver list.
pub const DRIVER: &str = "ASIO";
/// The notice Steinberg asks for wherever ASIO is named.
pub const NOTICE: &str = "ASIO is a registered trademark of Steinberg Media Technologies GmbH.";
/// The logo's name for a screen reader.
pub const LABEL: &str = "ASIO Compatible";

const HEIGHT: f32 = 52.0;
const PNG: &[u8] =
    include_bytes!("../../../../resources/logos/asio/ASIO-compatible-logo-Steinberg-TM-BW.png");

pub fn picture(ui: &mut Ui) -> Option<Picture> {
    let logo = Raster::from_png(PNG).ok()?;
    let size = Size::new(HEIGHT * logo.width as f32 / logo.height as f32, HEIGHT);
    Some(Picture::new(ui, logo, size, LABEL))
}
