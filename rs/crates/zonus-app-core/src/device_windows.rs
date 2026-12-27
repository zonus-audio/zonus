//! Device editor windows (C++ `MainComponent::openDeviceEditor`, `closeDeviceWindows`,
//! `DeviceWindow`): one floating window per device, opened by Edit or a double click on its block.
//!
//! - **Already open: brought forward, left where it is.** Rebuilding it would throw away a window
//!   somebody has placed and sized.
//! - **Opens pinned, above the others.** The editor is what the person is working in, so its window
//!   opens pinned: the pin is the floating window's own (its dock header's), it lives in the layout
//!   window's `always_on_top`, and it stays until the person lets it go.
//! - **Opening one closes the unpinned others.** Pinned ones stay -- the pin is what keeps a window
//!   while another editor opens, so only a window the person has unpinned goes to make room.
//! - **A device gone takes its window**, whatever its pin says: a pin keeps a window while you
//!   work, not after the plug-in it shows is gone.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::dock_layout::DockLayout;
use crate::fx_chain_scene::device_name;
use crate::geometry::Rect;
use crate::opened_panels;
use crate::preset_catalog::DeviceInfo;

/// A device window's panel id is this and its device box's id.
pub const PANEL_PREFIX: &str = "dev:";
/// How far clear of the click that opened it a window lands.
const ANCHOR_GAP: i32 = 12;

pub fn panel_id_for(device: Uuid) -> String {
    format!("{PANEL_PREFIX}{}", device.hyphenated())
}

/// The device a panel id names, if it is a device window's.
pub fn device_of_panel(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id.strip_prefix(PANEL_PREFIX)?)
        .ok()
        .filter(|d| !d.is_nil())
}

/// A device window's layout window id.
pub fn window_id_for(device: Uuid) -> String {
    format!("devwin-{}", device.simple())
}

/// A window `w` x `h` near the click at `anchor` (C++ `DeviceWindow::positionNear`): down and to
/// the right of it by a gap, never on it -- the anchor is the control that opened the window, and a
/// window covering it hides the thing the window is about. Without room it flips to the other
/// side rather than sliding back over the click; then it is kept on `screen`.
pub fn bounds_near(anchor: (i32, i32), w: i32, h: i32, screen: Rect) -> Rect {
    let mut x = anchor.0 + ANCHOR_GAP;
    let mut y = anchor.1 + ANCHOR_GAP;
    if x + w > screen.right() {
        x = (anchor.0 - ANCHOR_GAP - w).max(screen.x);
    }
    if y + h > screen.bottom() {
        y = (anchor.1 - ANCHOR_GAP - h).max(screen.y);
    }
    let (w, h) = (w.min(screen.w), h.min(screen.h));
    Rect::new(
        x.clamp(screen.x, screen.right() - w),
        y.clamp(screen.y, screen.bottom() - h),
        w,
        h,
    )
}

/// What opening a device's window did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// It was open: bring its window forward.
    AlreadyOpen(String),
    /// Opened under `id`; `closed` are the unpinned windows' devices that went to make room.
    Opened { id: String, closed: Vec<Uuid> },
    /// No such device.
    Nothing,
}

/// Which editor placement `DeviceWindows::fit_to_editor` is asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The first since the editor opened: its window takes the editor's size.
    First,
    /// A later one of an editor that keeps a fixed size: its window always fits it.
    Fixed,
    /// A later one of a resizable editor: the window is left as the person made it.
    Resizable,
}

#[derive(Debug, Default)]
pub struct DeviceWindows {
    /// The open devices and the tracks they are on.
    open: Vec<(Uuid, Uuid)>,
}

impl DeviceWindows {
    pub fn is_open(&self, layout: &DockLayout, device: Uuid) -> bool {
        self.open.iter().any(|(d, _)| *d == device)
            && opened_panels::is_shown(layout, &panel_id_for(device))
    }

    /// The open devices.
    pub fn devices(&self) -> Vec<Uuid> {
        self.open.iter().map(|(d, _)| *d).collect()
    }

    /// The track a window's device is on.
    pub fn owner(&self, device: Uuid) -> Option<Uuid> {
        self.open
            .iter()
            .find(|(d, _)| *d == device)
            .map(|(_, t)| *t)
    }

    /// The window's tab and title: the device's name and its track's.
    pub fn title(&self, project: &Project, registry: &[DeviceInfo], device: Uuid) -> String {
        let track = self
            .owner(device)
            .or_else(|| project.track_of_device(device));
        format!(
            "{}  \u{2014}  {}",
            device_name(project, device, registry),
            track.map(|t| project.track_name(t)).unwrap_or_default()
        )
    }

    fn pinned(layout: &DockLayout, device: Uuid) -> bool {
        let id = panel_id_for(device);
        layout
            .windows
            .iter()
            .any(|w| w.always_on_top && w.root.contains_panel(&id))
    }

    /// `device`'s window opened pinned at `size` (the editor's, with its header), near `anchor`
    /// (the click that asked, in screen pixels) when there is one, else centred on `screen`.
    pub fn open(
        &mut self,
        layout: &mut DockLayout,
        project: &Project,
        device: Uuid,
        anchor: Option<(i32, i32)>,
        size: (i32, i32),
        screen: Rect,
    ) -> Opened {
        let id = panel_id_for(device);
        if self.is_open(layout, device) {
            return Opened::AlreadyOpen(id);
        }
        let Some(track) = project.track_of_device(device) else {
            return Opened::Nothing;
        };
        let closed: Vec<Uuid> = self
            .open
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| !Self::pinned(layout, *d))
            .collect();
        for d in &closed {
            self.close(layout, *d);
        }
        // No click to stand beside: centred, as C++ `centreWithSize`.
        let b = match anchor {
            Some(a) => bounds_near(a, size.0, size.1, screen),
            None => Rect::new(
                screen.x + ((screen.w - size.0) / 2).max(0),
                screen.y + ((screen.h - size.1) / 2).max(0),
                size.0,
                size.1,
            ),
        };
        layout.detach_to_new_window(&id, &window_id_for(device), [b.x, b.y, b.w, b.h], true);
        self.open.push((device, track));
        Opened::Opened { id, closed }
    }

    /// `device`'s window resized so that the editor's place, laid out at `place`, becomes `took`,
    /// the size the editor kept (a fixed-size editor, or one that rounded the request): the chrome
    /// around the place stays as it is. A resizable editor's window is fitted only when it opens;
    /// after that its size is the person's, even below the editor's minimum (pulling it back fought
    /// every step of a drag). The new size, or None when it already fits, is not to be fitted, or
    /// there is no such window.
    pub fn fit_to_editor(
        &self,
        layout: &mut DockLayout,
        device: Uuid,
        place: (f32, f32),
        took: (u32, u32),
        fit: Fit,
    ) -> Option<(i32, i32)> {
        if fit == Fit::Resizable {
            return None;
        }
        let id = window_id_for(device);
        let win = layout.windows.iter_mut().find(|w| w.id == id)?;
        // Rounded up: a place a fraction short of the editor would clip its last row.
        let fit = |outer: i32, inner: f32, editor: u32| {
            ((outer as f32 - inner + editor as f32).ceil() as i32).max(1)
        };
        let size = (fit(win.w, place.0, took.0), fit(win.h, place.1, took.1));
        if size == (win.w, win.h) {
            return None;
        }
        (win.w, win.h) = size;
        Some(size)
    }

    /// `device`'s window put away.
    pub fn close(&mut self, layout: &mut DockLayout, device: Uuid) {
        opened_panels::close_for_good(layout, &panel_id_for(device));
        self.open.retain(|(d, _)| *d != device);
    }

    /// The windows the dock no longer shows, or whose device left the graph (removed, or undone
    /// away), dropped -- their devices.
    pub fn prune(&mut self, layout: &mut DockLayout, project: &Project) -> Vec<Uuid> {
        let gone: Vec<Uuid> = self
            .open
            .iter()
            .map(|(d, _)| *d)
            .filter(|d| {
                !opened_panels::is_shown(layout, &panel_id_for(*d))
                    || project.track_of_device(*d).is_none()
            })
            .collect();
        for d in &gone {
            self.close(layout, *d);
        }
        gone
    }
}

/// Whether an editor sticks out of its place: it kept a size bigger than the place it was given,
/// after its first placement (which fits the window to it). A fixed one gets its window fitted
/// instead; a resizable one shrunk below its minimum overflows (C++ `DeviceEditor`'s
/// `tooSmallLabel`).
pub fn editor_overflows(first: bool, resizable: bool, took: (u32, u32), place: (f32, f32)) -> bool {
    !first && resizable && (took.0 as f32 > place.0 + 0.5 || took.1 as f32 > place.1 + 0.5)
}
