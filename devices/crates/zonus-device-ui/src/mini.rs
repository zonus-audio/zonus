//! A device's mini view painted with `zonus-ui` and drawn into the host's pixels by
//! `zonus-ui-raster`, so a mini view draws with the same code
//! and the same look as its editor.
//!
//! A `Ui` takes about 20 ms to make (its fonts and text contexts) and is not `Send`, while a
//! `MiniView` must be. So every mini view of the library on a thread shares one `Ui`, made on that
//! thread the first time one renders there, and each instance is a window of it, sized to what the
//! host asks. The host calls `mini-view/1` on its main thread only, so in practice there is one.
//! What an instance owns itself, and moves with it, is its renderer and its caches.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use zonus_device_sdk::{EditorContext, MiniView};
use zonus_ui::{Colour, LayoutCtx, PaintCtx, Point, Size, Ui, Widget, WindowKey};
use zonus_ui_raster::{PixelOrder, Rasterizer, Target};

/// What a device's mini view shows, painted with `zonus-ui` in the picture's own pixels (the host
/// asks for a size in pixels, and the picture is drawn at scale 1, as the C++ drew into an image).
pub trait MiniPicture: 'static {
    /// Takes what the picture shows from the device (its values, its meters) before a render, a
    /// handle lookup or a drag.
    fn update(&mut self, device: &EditorContext);

    fn paint(&self, ctx: &mut PaintCtx);

    /// Whether the picture moves with the audio (redrawn on the host's meter tick).
    fn is_live(&self) -> bool {
        false
    }

    /// The handle at `at` in a picture of `size`, if any.
    fn handle_at(&self, _size: Size, _at: Point) -> Option<i32> {
        None
    }

    /// What dragging `handle` to `at` sets: (parameter key, plain value) pairs.
    fn drag_to(&self, _handle: i32, _size: Size, _at: Point) -> Vec<(&'static str, f64)> {
        Vec::new()
    }
}

/// The picture as the window's root widget.
struct Root<P: MiniPicture>(P);

impl<P: MiniPicture> Widget for Root<P> {
    fn layout(&mut self, _: &mut LayoutCtx, _: Size) {}

    fn paint(&mut self, ctx: &mut PaintCtx) {
        self.0.paint(ctx);
    }
}

/// The thread's `Ui` and each instance's window in it.
struct Shared {
    ui: Ui,
    windows: HashMap<u64, WindowKey>,
    /// The `Ui`'s theme follows the host's, as the editors' do: a mixer slot in the app's colours.
    theme: crate::theme::ThemeFollower,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A [`MiniPicture`] as the SDK's [`MiniView`]: what `DeviceDef::mini_view` makes.
pub struct PictureMiniView<P: MiniPicture> {
    id: u64,
    make: fn() -> P,
    raster: Rasterizer,
}

impl<P: MiniPicture> PictureMiniView<P> {
    pub fn new(make: fn() -> P) -> Self {
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            make,
            raster: Rasterizer::new(),
        }
    }

    /// Runs `f` with this instance's window, `width` x `height`, its picture updated from `device`
    /// and laid out and painted: made on the first call on this thread, resized when the size
    /// moved.
    fn with_window<R>(
        &mut self,
        device: &EditorContext,
        width: u32,
        height: u32,
        f: impl FnOnce(&mut Ui, WindowKey, &mut Rasterizer) -> R,
    ) -> R {
        let size = Size::new(width as f32, height as f32);
        SHARED.with_borrow_mut(|shared| {
            let shared = shared.get_or_insert_with(|| Shared {
                ui: Ui::new(Instant::now()),
                windows: HashMap::new(),
                theme: crate::theme::ThemeFollower::new(),
            });
            shared.theme.apply(&mut shared.ui, device);
            let make = self.make;
            let key = *shared
                .windows
                .entry(self.id)
                .or_insert_with(|| shared.ui.add_window(Root(make()), size, 1.0));
            let ui = &mut shared.ui;
            ui.resize_window(key, size, 1.0);
            if let Some(root) = ui.root(key) {
                ui.with_widget::<Root<P>, _>(root, |w, ctx| {
                    w.0.update(device);
                    ctx.request_paint();
                });
            }
            let now = Instant::now();
            ui.layout(key, now);
            ui.frame(key, now);
            f(ui, key, &mut self.raster)
        })
    }

    /// Runs `f` on the picture, updated from `device`.
    fn with_picture<R>(
        &mut self,
        device: &EditorContext,
        width: u32,
        height: u32,
        f: impl FnOnce(&P) -> R,
    ) -> Option<R> {
        self.with_window(device, width, height, |ui, key, _| {
            let root = ui.root(key)?;
            ui.widget::<Root<P>>(root).map(|w| f(&w.0))
        })
    }
}

impl<P: MiniPicture> Drop for PictureMiniView<P> {
    fn drop(&mut self) {
        // Only the thread that made the window can close it; elsewhere the window stays with its
        // thread's `Ui` (a host destroys plugins on its main thread, where they were drawn).
        let _ = SHARED.try_with(|s| {
            if let Ok(mut s) = s.try_borrow_mut()
                && let Some(shared) = s.as_mut()
                && let Some(key) = shared.windows.remove(&self.id)
            {
                shared.ui.remove_window(key);
            }
        });
    }
}

impl<P: MiniPicture + Default> Default for PictureMiniView<P> {
    fn default() -> Self {
        Self::new(P::default)
    }
}

impl<P: MiniPicture> MiniView for PictureMiniView<P> {
    fn is_live(&self) -> bool {
        // Liveness is the picture type's, not its state's: a fresh one answers.
        (self.make)().is_live()
    }

    fn render(
        &mut self,
        device: &EditorContext,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        stride: usize,
        background_argb: u32,
    ) -> bool {
        // 0xAARRGGBB to the toolkit's 0xRRGGBBAA.
        let bg = Colour::rgba(background_argb.rotate_left(8));
        self.with_window(device, width, height, |ui, key, raster| {
            let target = Target {
                pixels,
                width,
                height,
                stride,
                order: PixelOrder::Bgra,
            };
            raster.render(ui, key, bg, target)
        })
    }

    fn handle_at(
        &mut self,
        device: &EditorContext,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Option<i32> {
        let size = Size::new(width as f32, height as f32);
        let at = Point::new(x as f32, y as f32);
        self.with_picture(device, width, height, |p| p.handle_at(size, at))
            .flatten()
    }

    fn drag_to(
        &mut self,
        device: &EditorContext,
        handle: i32,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Vec<(&'static str, f64)> {
        let size = Size::new(width as f32, height as f32);
        let at = Point::new(x as f32, y as f32);
        self.with_picture(device, width, height, |p| p.drag_to(handle, size, at))
            .unwrap_or_default()
    }
}
