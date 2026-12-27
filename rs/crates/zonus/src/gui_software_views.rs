//! A plug-in face the app draws (C++ `JsfxPluginEditor`; lane D's `SoftwareView`): while its
//! device window is up, a frame about thirty times a second -- the pointer handed over immediately
//! before it, then the keys, then the frame drawn into the window's `SoftwareViewWidget`. Shown
//! again only when the plug-in drew, so a still `@gfx` costs no repaint; each view keeps one image
//! and replaces its pixels (`Ui::replace_image`), so the GPU atlas does not grow frame by frame.

use std::time::{Duration, Instant};

use zonus_app_core::keys::{forwarded_key, forwarded_mods};
use zonus_app_ui::software_view::{SoftwareViewWidget, ViewKey, ViewPointer};
use zonus_box::Uuid;
use zonus_plugin_api::view::ViewMouse;
use zonus_plugin_api::zonus::ForwardedKey;
use zonus_ui::{Raster, Ui};

use super::super::ZonusApp;

/// REAPER runs `@gfx` at about this; faster buys frames nobody asked for.
const FRAME: Duration = Duration::from_millis(33);
/// The size a view that names none gets (C++: "whatever the host gives me" needs a default).
const DEFAULT_VIEW: (i32, i32) = (600, 400);

/// One open software view.
#[derive(Default)]
pub struct SoftView {
    /// A frame was drawn: the plug-in drops keys sent before its first, so none are sent then.
    rendered: bool,
}

/// The logical size a view asks for, a default where it names none.
pub(super) fn view_size((w, h): (u32, u32)) -> (i32, i32) {
    (
        if w > 0 { w as i32 } else { DEFAULT_VIEW.0 },
        if h > 0 { h as i32 } else { DEFAULT_VIEW.1 },
    )
}

/// The pointer in the plug-in's pixels: the widget's times the frame's scale, so a script that
/// hit-tests its own drawing does not miss by half on a Retina display.
fn view_mouse(p: &ViewPointer, scale: f32) -> ViewMouse {
    let buttons = [
        (p.left, ViewMouse::LEFT),
        (p.middle, ViewMouse::MIDDLE),
        (p.right, ViewMouse::RIGHT),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(0, |bits, (_, b)| bits | b);
    ViewMouse {
        x: (p.x * scale).round() as i32,
        y: (p.y * scale).round() as i32,
        buttons,
        modifiers: forwarded_mods(zonus_app_ui::convert::mods(&p.modifiers)),
        wheel: p.wheel,
        hwheel: p.hwheel,
    }
}

/// A key in the codes of CLAP key-forward (the key layer's `forwarded_key`); None for a modifier
/// alone or a key it has no code for.
fn forwarded(k: &ViewKey) -> Option<ForwardedKey> {
    let press = zonus_app_ui::convert::key_press(k)?;
    let text = k.text.as_deref().and_then(|t| t.chars().next());
    forwarded_key(&press, text)
}

/// B, G, R, A as the plug-in drew them, into the toolkit's R, G, B, A -- opaque: the view is the
/// plug-in's whole face, and a script leaves alpha as it pleases.
fn to_rgba(mut px: Vec<u8>) -> Vec<u8> {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    px
}

impl ZonusApp {
    /// `device`'s window shows its software view, if its plug-in draws one; whether it does.
    pub(super) fn open_software_view(&mut self, ui: &mut Ui, device: Uuid) -> bool {
        let has = self.audio.handle.devices_mut().is_some_and(|mut set| {
            set.get_mut(device)
                .and_then(|d| d.instance_mut())
                .and_then(|i| i.software_view())
                .is_some()
        });
        let Some(view) = self.fx.devices.views.get(&device).filter(|_| has) else {
            return false;
        };
        view.use_software_view(ui, true);
        self.fx.devices.software.entry(device).or_default();
        self.fx.devices.notes.insert(device, String::new());
        true
    }

    /// Its window gone: the frame let go.
    pub(super) fn close_software_view(&mut self, ui: &mut Ui, device: Uuid) {
        if self.fx.devices.software.remove(&device).is_none() {
            return;
        }
        let Some(widget) = self.fx.devices.views.get(&device).map(|v| v.software()) else {
            return;
        };
        let old = ui
            .with_widget::<SoftwareViewWidget, _>(widget, |w, _| w.set_frame(None))
            .flatten();
        if let Some(old) = old {
            ui.remove_image(old);
        }
    }

    /// A frame of every open software view; when the next is due, while any is open.
    pub(crate) fn poll_software_views(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let devices: Vec<Uuid> = self.fx.devices.software.keys().copied().collect();
        let scale = self.main_window().and_then(|w| ui.scale(w)).unwrap_or(1.0);
        for device in &devices {
            self.software_frame(ui, *device, scale);
        }
        (!devices.is_empty()).then_some(now + FRAME)
    }

    fn software_frame(&mut self, ui: &mut Ui, device: Uuid, window_scale: f32) {
        let Some(widget) = self.fx.devices.views.get(&device).map(|v| v.software()) else {
            return;
        };
        let Some(rect) = ui.rect(widget).filter(|r| r.w >= 1.0 && r.h >= 1.0) else {
            return;
        };
        let rendered = self
            .fx
            .devices
            .software
            .get(&device)
            .is_some_and(|s| s.rendered);
        let Some((pointer, typed)) =
            ui.with_widget::<SoftwareViewWidget, _>(widget, |w, _| w.take_input())
        else {
            return;
        };
        let Some(mut set) = self.audio.handle.devices_mut() else {
            return;
        };
        let Some(view) = set
            .get_mut(device)
            .and_then(|d| d.instance_mut())
            .and_then(|i| i.software_view())
        else {
            return;
        };
        let scale = if view.wants_retina() {
            window_scale.max(1.0)
        } else {
            1.0
        };
        let (pw, ph) = (
            (rect.w * scale).round().max(1.0) as u32,
            (rect.h * scale).round().max(1.0) as u32,
        );
        view.mouse(view_mouse(&pointer, scale));
        if rendered {
            for k in &typed {
                if let Some(f) = forwarded(k) {
                    view.key(f, k.is_press());
                }
            }
        }
        let mut px = vec![0u8; pw as usize * ph as usize * 4];
        let drew = view.render(&mut px, pw, ph, pw as usize * 4, f64::from(scale));
        drop(set);
        if let Some(s) = self.fx.devices.software.get_mut(&device) {
            s.rendered = true;
        }
        if !drew && rendered {
            return;
        }
        let Ok(raster) = Raster::from_rgba(pw, ph, to_rgba(px)) else {
            return;
        };
        // One image per view, its pixels replaced under the same id: the GPU atlas rewrites it in
        // place, where a new image a frame (about thirty a second) filled the atlas, which evicts
        // nothing, and the view went dark within seconds.
        let shown = ui
            .with_widget::<SoftwareViewWidget, _>(widget, |w, _| w.frame())
            .flatten();
        if let Some(id) = shown.filter(|id| ui.image(*id).is_some()) {
            ui.replace_image(id, raster);
            return;
        }
        let image = ui.add_image(raster);
        let old = ui
            .with_widget::<SoftwareViewWidget, _>(widget, |w, ctx| {
                ctx.request_paint();
                w.set_frame(Some(image))
            })
            .flatten();
        if let Some(old) = old {
            ui.remove_image(old);
        }
    }
}
