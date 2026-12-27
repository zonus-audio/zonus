//! The mixer's insert positions in the app (C++ `MixerView::insertsMouseDown` and
//! `showInsertMenu`): a press on a device opens its window, an empty position opens the plug-in
//! browser, and `+N more` opens the track's FX panel. A right-click on a device opens its menu.

use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::insert_column::{self as ic, InsertChoice, InsertPress};
use zonus_app_core::mixer_columns::{self as cols, InsertCell};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::mixer_sends::MixerMenuFor;

/// A handle dragged in a device's picture: the device, its handle, the picture's rect, and the
/// keys the drag has set with their latest values.
#[derive(Clone, Debug)]
pub struct HandleDrag {
    device: Uuid,
    handle: u32,
    area: IRect,
    edits: Vec<(String, f64)>,
}

impl ZonusApp {
    /// What insert position `i` of `track`'s strip shows now.
    pub(crate) fn mixer_insert_cell(&self, track: Uuid, i: usize) -> Option<InsertCell> {
        let (s, r) = self
            .mixer
            .placed()
            .into_iter()
            .find(|(s, _)| s.id == track)?;
        cols::insert_cells(&s.chain, r.inserts.len(), &self.mixer.stand_ins)
            .get(i)
            .cloned()
    }

    /// A press on insert position `i` (at `rect`, the mixer's pixels).
    pub(crate) fn mixer_insert_press(&mut self, ui: &mut Ui, track: Uuid, i: usize, rect: IRect) {
        let Some(cell) = self.mixer_insert_cell(track, i) else {
            return;
        };
        match ic::press(&cell) {
            InsertPress::OpenDevice(d) => self.request_device_window(d),
            InsertPress::AddPlugin => self.open_mixer_plugin_browser(ui, track, rect),
            InsertPress::OpenFx => {
                let pad = self.mixer_pad_for_fx(ui, rect);
                self.request_track_fx(track, pad);
            }
        }
    }

    /// A right-click on insert position `i`: a device's menu. False on an empty position.
    pub(crate) fn mixer_insert_context(
        &mut self,
        ui: &mut Ui,
        track: Uuid,
        i: usize,
        rect: IRect,
    ) -> bool {
        let Some(InsertCell::Device { device, label, .. }) = self.mixer_insert_cell(track, i)
        else {
            return false;
        };
        // Whether the running device draws a mini view is the engine's to say.
        let draws = self.audio.handle.running_devices().has_mini_view(device);
        let rows = ic::menu(
            &self.session.project,
            track,
            device,
            &label,
            draws,
            self.mixer.options.show_insert_previews,
        );
        self.show_mixer_menu_for(ui, &rows, rect, MixerMenuFor::Insert { track, device });
        true
    }

    /// A press on a mini graph's bottom edge: its drag begins. False off every edge.
    pub(crate) fn mixer_preview_press(&mut self, x: f32, y: f32) -> bool {
        let Some((_, _, device)) = self.mixer.preview_edge_at(x as i32, y as i32) else {
            return false;
        };
        let (stored, height, _) = self.session.project.effect_mixer_preview(device);
        self.mixer_press = Some(super::mixer::MixerPress::PreviewEdge {
            device,
            start_y: y,
            start_h: zonus_app_core::mixer_insert_layout::preview_height_or(
                stored.then_some(height),
            ),
        });
        true
    }

    /// The edge `dy` from where it was pressed: the preview follows 1:1, as view state written as
    /// it goes (no undo step: looking is not editing).
    pub(crate) fn mixer_preview_drag(&mut self, ui: &mut Ui, device: Uuid, dy: i32, start_h: i32) {
        let p = &mut self.session.project;
        let (_, _, graph_on) = p.effect_mixer_preview(device);
        let h = zonus_app_core::mixer_insert_layout::drag_preview_height(start_h, dy);
        p.set_effect_mixer_preview(device, h, graph_on);
        self.refresh_mixer(ui);
    }

    /// A press on a handle the device drew in its picture: its drag begins. False elsewhere.
    pub(crate) fn mixer_handle_press(&mut self, x: f32, y: f32) -> bool {
        let Some((device, area)) = self.mixer.mini_at(x as i32, y as i32) else {
            return false;
        };
        let (w, h) = (area.w as u32, area.h as u32);
        let (lx, ly) = (x as i32 - area.x, y as i32 - area.y);
        let devices = self.audio.handle.running_devices();
        let Some(handle) = devices.mini_view_handle_at(device, w, h, lx, ly) else {
            return false;
        };
        self.mixer_press = Some(super::mixer::MixerPress::MiniHandle(HandleDrag {
            device,
            handle,
            area,
            edits: Vec::new(),
        }));
        true
    }

    /// The handle at (x, y): the DEVICE says what that means -- it drew the picture -- and its
    /// answer is heard now; the release writes every key the drag touched, one undo step (a
    /// rebuild before it would put the box's values back).
    pub(crate) fn mixer_handle_drag(
        &mut self,
        ui: &mut Ui,
        mut d: HandleDrag,
        x: f32,
        y: f32,
        released: bool,
    ) {
        if !released {
            let devices = self.audio.handle.running_devices();
            let (lx, ly) = (x as i32 - d.area.x, y as i32 - d.area.y);
            let set = devices.mini_view_drag_to(
                d.device,
                d.handle,
                d.area.w as u32,
                d.area.h as u32,
                lx,
                ly,
            );
            for (k, v) in set {
                devices.set_param_live(d.device, &k, v);
                match d.edits.iter_mut().find(|(e, _)| *e == k) {
                    Some(e) => e.1 = v,
                    None => d.edits.push((k, v)),
                }
            }
            self.mixer_press = Some(super::mixer::MixerPress::MiniHandle(d));
            self.show_mixer(ui);
            return;
        }
        if d.edits.is_empty() {
            return;
        }
        let values: std::collections::BTreeMap<String, f32> =
            d.edits.into_iter().map(|(k, v)| (k, v as f32)).collect();
        self.session.project.set_effect_params(d.device, &values);
        self.after_send_edit(ui);
    }

    /// A choice from an insert's menu.
    pub(crate) fn mixer_insert_choice(&mut self, ui: &mut Ui, track: Uuid, device: Uuid, id: u32) {
        match ic::perform(&mut self.session.project, track, device, id) {
            InsertChoice::Open => self.request_device_window(device),
            InsertChoice::Edited => self.after_send_edit(ui),
            InsertChoice::View => self.refresh_mixer(ui),
            InsertChoice::Nothing => {}
        }
    }
}

impl ZonusApp {
    /// The devices on every track whose running instance draws a mini view.
    pub(crate) fn mixer_mini_views(&self) -> Vec<Uuid> {
        let devices = self.audio.handle.running_devices();
        let p = &self.session.project;
        p.tracks()
            .into_iter()
            .flat_map(|t| p.effect_ids(t))
            .filter(|d| devices.has_mini_view(*d))
            .collect()
    }

    /// `scene`'s mini graphs drawn into its view: each device's pixels (B, G, R, A, as the
    /// extension writes them, turned to the toolkit's R, G, B, A) over the dark well, again when
    /// what they were drawn from moved, and every meter tick for a live one.
    pub(crate) fn show_mixer_minis(&self, ui: &mut Ui, scene: &zonus_app_core::mixer::MixerScene) {
        let Some(i) = self.main_view() else {
            return;
        };
        let devices = self.audio.handle.running_devices();
        let p = &self.session.project;
        let held = match &self.mixer_press {
            Some(super::mixer::MixerPress::MiniHandle(d)) => Some(d.device),
            _ => None,
        };
        let wants: Vec<zonus_app_ui::mixer_minis::MiniWant> = scene
            .strips
            .iter()
            .flat_map(|s| s.minis.iter())
            .map(|(r, d)| zonus_app_ui::mixer_minis::MiniWant {
                device: *d,
                size: (r.w, r.h),
                fingerprint: zonus_app_core::mixer_previews::mini_fingerprint(p, *d, r.w, r.h),
                // A picture whose handle is held moves with it, as a live one does.
                live: devices.mini_view_is_live(*d) || held == Some(*d),
            })
            .collect();
        let bg = zonus_app_ui::colours::to_argb(ui.theme().colour(
            zonus_app_ui::theme::tokens::INK_DARK,
            zonus_ui::WidgetState::default(),
        ));
        let mut render = |d, w, h| {
            devices.render_mini_view(d, w, h, bg).map(|mut px| {
                for p in px.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                px
            })
        };
        self.views[i].1.set_mixer_minis(ui, &wants, &mut render);
    }
}
