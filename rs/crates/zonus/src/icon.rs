//! Zonus's icon: the SVG the app shows in the Dock, the app switcher and on its windows, and what
//! `zonus icon` writes from it. On macOS the `.iconset` for the app bundle (`rs/scripts/build.sh`
//! turns it into `Zonus.icns` with `iconutil`), through `zonus_ui::macos_app_icon_png`, so the
//! bundle's icon is the Dock's, pixel for pixel. Elsewhere a freedesktop `hicolor` theme folder
//! for the desktop entry, rasterised as zonus-ui draws the window icon, so the launcher's icon is
//! the taskbar's.

use std::path::Path;

pub(crate) const ICON: &[u8] = include_bytes!("../icon.svg");

/// The files of an `.iconset` as `iconutil` names them, each with its pixel size.
const ICONSET: [(&str, u32); 10] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
];

pub(crate) fn vector() -> Result<zonus_ui::Vector, String> {
    zonus_ui::Vector::from_svg(ICON).map_err(|e| format!("the app icon did not parse: {e}"))
}

/// Writes the icon's `.iconset` into `dir`, creating it.
pub(crate) fn write_iconset(dir: &Path) -> Result<(), String> {
    let icon = vector()?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, size) in ICONSET {
        let path = dir.join(name);
        std::fs::write(&path, zonus_ui::macos_app_icon_png(&icon, size))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// The sizes of the `hicolor` theme's PNGs.
const HICOLOR: [u32; 8] = [16, 24, 32, 48, 64, 128, 256, 512];

/// Writes the icon into `dir` as a freedesktop `hicolor` theme folder, creating it:
/// `<n>x<n>/apps/zonus.png` for each size and `scalable/apps/zonus.svg`.
pub(crate) fn write_hicolor(dir: &Path) -> Result<(), String> {
    let icon = vector()?;
    let write = |rel: String, bytes: &[u8]| {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    for n in HICOLOR {
        write(
            format!("{n}x{n}/apps/zonus.png"),
            &icon.rasterize(n, n).to_png(),
        )?;
    }
    write("scalable/apps/zonus.svg".into(), ICON)
}

/// The sizes of the Windows icon's images: what Explorer and the taskbar ask for at 100% to 200%.
const ICO: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// A size as an `.ico` image: a 32-bit bitmap (a `BITMAPINFOHEADER`, the rows bottom up in
/// straight-alpha BGRA, then an empty AND mask). Explorer drew the sizes it lists files at black
/// when they were PNGs (the user, 2026-12-20); a PNG is only for 256 px.
fn ico_bitmap(r: &zonus_ui::Raster) -> Vec<u8> {
    let (w, h) = (r.width as usize, r.height as usize);
    let mask_row = w.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + w * h * 4 + mask_row * h);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(r.width as i32).to_le_bytes());
    out.extend_from_slice(&(2 * r.height as i32).to_le_bytes()); // the colours and the mask
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&[0; 4]); // BI_RGB
    out.extend_from_slice(&u32::try_from(w * h * 4 + mask_row * h).unwrap_or(0).to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution, palette
    for row in r.pixels.chunks_exact(w * 4).rev() {
        for p in row.chunks_exact(4) {
            let a = p[3];
            let straight = |c: u8| match a {
                0 => 0,
                _ => ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8,
            };
            out.extend_from_slice(&[straight(p[2]), straight(p[1]), straight(p[0]), a]);
        }
    }
    out.resize(out.len() + mask_row * h, 0);
    out
}

/// The icon as a Windows `.ico`: each size a bitmap, 256 px a PNG (`ico_bitmap`).
/// `crates/zonus/zonus.ico`, which `build.rs` puts into `zonus.exe` so Explorer shows it, is
/// this file.
pub(crate) fn ico() -> Result<Vec<u8>, String> {
    let icon = vector()?;
    let images: Vec<(u32, Vec<u8>)> = ICO
        .iter()
        .map(|&n| {
            let r = icon.rasterize(n, n);
            (n, if n >= 256 { r.to_png() } else { ico_bitmap(&r) })
        })
        .collect();
    let count = u16::try_from(images.len()).expect("a few sizes");
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]); // reserved; 1: an icon
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (n, png) in &images {
        // A side of 256 is written 0.
        let side = u8::try_from(*n).unwrap_or(0);
        out.extend_from_slice(&[side, side, 0, 0]); // no palette, reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&u32::try_from(png.len()).expect("small").to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset).expect("small").to_le_bytes());
        offset += png.len();
    }
    for (_, png) in &images {
        out.extend_from_slice(png);
    }
    Ok(out)
}

/// Writes the icon into `dir` as `zonus.ico`, creating it.
pub(crate) fn write_ico(dir: &Path) -> Result<(), String> {
    let bytes = ico()?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join("zonus.ico");
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// What `zonus icon <dir>` writes on this platform.
pub(crate) fn write_platform_icons(dir: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        write_iconset(dir)
    } else if cfg!(windows) {
        write_ico(dir)
    } else {
        write_hicolor(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_iconset_holds_every_size_the_dock_icon_among_them() {
        let dir = std::env::temp_dir().join(format!("zonus-iconset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_iconset(&dir).unwrap();
        for (name, size) in ICONSET {
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let r = zonus_ui::Raster::from_png(&bytes).unwrap();
            assert_eq!((r.width, r.height), (size, size), "{name}");
        }
        let largest = std::fs::read(dir.join("icon_512x512@2x.png")).unwrap();
        assert!(
            largest == zonus_ui::macos_app_icon_png(&vector().unwrap(), 1024),
            "the 1024 px file is the Dock's icon"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_hicolor_folder_holds_every_size_and_the_svg() {
        let dir = std::env::temp_dir().join(format!("zonus-hicolor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_hicolor(&dir).unwrap();
        for n in HICOLOR {
            let bytes = std::fs::read(dir.join(format!("{n}x{n}/apps/zonus.png"))).unwrap();
            let r = zonus_ui::Raster::from_png(&bytes).unwrap();
            assert_eq!((r.width, r.height), (n, n));
        }
        assert_eq!(
            std::fs::read(dir.join("scalable/apps/zonus.svg")).unwrap(),
            ICON
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The `.ico` lists each size at the offset and length of its image (a bitmap, 256 px a PNG); on
    /// Windows it is the `zonus.ico` `build.rs` puts into the executable.
    #[test]
    fn the_ico_holds_every_size_256_px_as_a_png_the_rest_as_bitmaps() {
        let ico = ico().unwrap();
        let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
        assert_eq!((u16_at(2), usize::from(u16_at(4))), (1, ICO.len()));
        for (k, n) in ICO.into_iter().enumerate() {
            let entry = 6 + 16 * k;
            assert_eq!(u32::from(ico[entry]), n % 256, "the side, 0 for 256");
            let (len, at) = (u32_at(entry + 8), u32_at(entry + 12));
            if n >= 256 {
                let r = zonus_ui::Raster::from_png(&ico[at..at + len]).unwrap();
                assert_eq!((r.width, r.height), (n, n));
            } else {
                let mask = (n as usize).div_ceil(32) * 4 * n as usize;
                assert_eq!(len, 40 + (n * n * 4) as usize + mask, "{n} px: a 32-bit bitmap");
                assert_eq!((u32_at(at + 4), u32_at(at + 8)), (n as usize, 2 * n as usize));
                assert_eq!(u16_at(at + 14), 32);
            }
        }
        if cfg!(windows) {
            assert!(
                ico == include_bytes!("../zonus.ico"),
                "zonus.ico is out of date: `zonus icon crates/zonus` writes it again"
            );
        }
    }
}
