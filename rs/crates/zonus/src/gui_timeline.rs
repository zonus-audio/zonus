//! Editing the strips under the ruler (the C++ `TempoLane`'s mouse): the tempo lane's points
//! added, removed, dragged and boxed. A tempo edit moves everything on the timeline, so the
//! arrangement and the engine take the map again.

use zonus_app_core::clip_commands::KeyFocus;
use zonus_app_core::marker_edit::{MarkerGesture, MarkerRelease};
use zonus_app_core::point_lane::ClickMods;
use zonus_app_core::tempo_edit::{TempoGesture, TempoRelease};
use zonus_model::typed_value;

use super::clips::NameTarget;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// The tempo lane's height, as the panel built it.
    pub(super) fn tempo_height(&self) -> f32 {
        self.model.settings.tempo_lane_height.clamp(24, 160) as f32
    }

    /// The pointer over the tempo lane with nothing held: the ⇧ point tool's cursor (C++
    /// `TempoLane::getMouseCursor`).
    pub(crate) fn tempo_hover(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let tool = self.point_tool_held(ui);
        let p = &self.session.project;
        let h = self.tempo_height();
        let at = self.arrangement.tempo_cursor(p, &self.view, x, y, h, tool);
        if let Some(panel) = self.main_arrangement() {
            panel.set_tempo_cursor(ui, super::clips::lane_cursor_icon(at));
        }
    }

    /// The pointer over the marker lane with nothing held: the ⇧ point tool's cursor, else ↔ on a
    /// region's edge (C++ `MarkerLane::getMouseCursor`).
    pub(crate) fn marker_hover(&mut self, ui: &mut Ui, x: f32) {
        let tool = self.point_tool_held(ui);
        let p = &self.session.project;
        let at = self.arrangement.marker_cursor(p, &self.view, x, tool);
        if let Some(panel) = self.main_arrangement() {
            panel.set_marker_cursor(ui, super::clips::lane_cursor_icon(at));
        }
    }

    /// The keymap's point tool is what the modifiers held now mean.
    fn point_tool_held(&self, ui: &Ui) -> bool {
        let mods = zonus_app_ui::convert::mods(&ui.modifiers());
        self.held(mods)
            .is(zonus_app_core::keymap_defaults::role::POINT_TOOL)
    }

    /// A press on the tempo lane; `mods` say what the modifiers held mean.
    pub(crate) fn tempo_press(&mut self, ui: &mut Ui, x: f32, y: f32, clicks: u8, mods: ClickMods) {
        self.key_focus = KeyFocus::Tempo;
        let h = self.tempo_height();
        // A double click: a point where there is none, or ⌥ on one flips ramp and jump.
        if clicks >= 2 && !mods.point_tool {
            self.arrangement.tempo_gesture = None;
            let p = &mut self.session.project;
            if self
                .arrangement
                .tempo_double_click(p, &self.view, x, y, h, mods)
            {
                self.after_tempo_edit(ui);
            }
            return;
        }
        let (g, edited) = TempoGesture::press(
            &self.arrangement,
            &mut self.session.project,
            &mut self.view,
            x,
            y,
            h,
            mods,
        );
        self.arrangement.tempo_gesture = g;
        if edited {
            self.after_tempo_edit(ui);
        } else {
            self.show_arrangement(ui);
        }
    }

    pub(crate) fn tempo_drag(&mut self, ui: &mut Ui, x: f32, y: f32, command: bool) {
        let h = self.tempo_height();
        if let Some(mut g) = self.arrangement.tempo_gesture.take() {
            g.drag_to(
                &self.arrangement,
                &self.session.project,
                &mut self.view,
                x,
                y,
                h,
                command,
            );
            self.arrangement.tempo_gesture = Some(g);
            self.show_arrangement(ui);
        }
    }

    pub(crate) fn tempo_release(&mut self, ui: &mut Ui, command: bool) {
        let Some(g) = self.arrangement.tempo_gesture.take() else {
            return;
        };
        match g.release(
            &self.arrangement,
            &mut self.session.project,
            &self.view,
            command,
        ) {
            TempoRelease::Edited => self.after_tempo_edit(ui),
            TempoRelease::Locate(at) => {
                self.locate(ui, at);
                self.show_arrangement(ui);
            }
            TempoRelease::EditBpm(i) => {
                self.show_arrangement(ui);
                self.open_tempo_bpm(ui, i);
            }
            TempoRelease::Nothing => self.show_arrangement(ui),
        }
    }

    /// The field over point `index`'s BPM label (`beginEditBpm`), at least 56 px wide.
    pub(crate) fn open_tempo_bpm(&mut self, ui: &mut Ui, index: usize) {
        let h = self.tempo_height();
        let p = &self.session.project;
        let (Some(rect), Some(pt)) = (
            self.arrangement.tempo_label_rect(p, &self.view, index, h),
            p.tempo_map().points().get(index).copied(),
        ) else {
            return;
        };
        self.view.select_tempo_point(index as i32);
        self.begin_naming(NameTarget::TempoBpm {
            index,
            beat: pt.beat,
        });
        if let Some(panel) = self.main_arrangement() {
            let r = (rect.0, rect.1, rect.2.max(56.0), rect.3);
            panel.open_tempo_bpm(ui, r, &typed_value::shown(pt.bpm, 2));
        }
    }

    /// A tempo typed for the point that was at `index` (found again by its beat if an undo moved
    /// the list): one undo step. Text that is not a tempo changes nothing.
    pub(crate) fn tempo_bpm_typed(&mut self, ui: &mut Ui, index: usize, beat: f64, text: &str) {
        let Some(bpm) = typed_value::number(text).filter(|b| *b > 0.0) else {
            return;
        };
        let p = &mut self.session.project;
        let pts = p.tempo_map().points().to_vec();
        let same = |i: usize| pts.get(i).is_some_and(|q| (q.beat - beat).abs() < 1.0e-9);
        let Some(at) = (if same(index) {
            Some(index)
        } else {
            (0..pts.len()).find(|&i| same(i))
        }) else {
            return;
        };
        p.set_tempo_point_bpm(at as i32, bpm);
        self.after_tempo_edit(ui);
    }

    /// The field over marker `index`'s name (`beginRename`).
    pub(super) fn open_marker_name(&mut self, ui: &mut Ui, index: i32) {
        let Some(h) = self
            .main_arrangement()
            .and_then(|panel| panel.markers)
            .and_then(|id| ui.rect(id))
            .map(|r| r.h)
        else {
            return;
        };
        // Scroll first, then measure: Tab can reach a marker off screen; the lanes scroll
        // sideways and the strip follows (C++ `MarkerLane::beginRename`).
        let p = &self.session.project;
        if let Some(area) = self.arrangement.marker_name_rect(p, &self.view, index, h)
            && self.arrangement.reveal(&self.view, area, true, false)
        {
            self.show_arrangement(ui);
        }
        let p = &self.session.project;
        let (Some(rect), Some(m)) = (
            self.arrangement.marker_name_rect(p, &self.view, index, h),
            p.markers().markers().get(index as usize).cloned(),
        ) else {
            return;
        };
        self.view.select_marker(index);
        self.begin_naming(NameTarget::Marker {
            index,
            start: m.start,
            length: m.length,
        });
        if let Some(panel) = self.main_arrangement() {
            panel.open_marker_name(ui, rect, &m.name);
        }
    }

    /// A name typed for the marker that was at `index` (found again by its span): one undo step;
    /// empty leaves a bare flag.
    pub(crate) fn marker_named(&mut self, ui: &mut Ui, index: i32, span: (i64, i64), text: &str) {
        let p = &mut self.session.project;
        let ms = p.markers().markers().to_vec();
        let same = |i: usize| ms.get(i).is_some_and(|m| (m.start, m.length) == span);
        let at = if same(index as usize) {
            Some(index as usize)
        } else {
            (0..ms.len()).find(|&i| same(i))
        };
        if let Some(at) = at {
            p.rename_marker(at as i32, text);
            self.refresh_arrangement(ui);
        }
    }

    /// A press on the marker lane: `held` is (snap bypass, the point tool, nothing held), `name`
    /// the marker whose painted name it is on.
    pub(crate) fn marker_press(
        &mut self,
        ui: &mut Ui,
        x: f32,
        clicks: u8,
        (snap_bypass, point_tool, plain): (bool, bool, bool),
        name: Option<i32>,
    ) {
        self.key_focus = KeyFocus::Markers;
        // A double click: a marker's name to type, or a new marker where there is none.
        if clicks >= 2 && !point_tool {
            self.arrangement.marker_gesture = None;
            let p = &self.session.project;
            match self.arrangement.marker_hit(p, &self.view, x, name) {
                Some((i, _)) => self.open_marker_name(ui, i),
                None => {
                    let snap = self.view.is_snap_enabled() != snap_bypass;
                    let a = &self.arrangement;
                    let at = a.grid_sample_at_x(p, &self.view, f64::from(x) + a.scroll_x, snap);
                    let name = p.markers().suggest_name();
                    let i = self.session.project.add_marker(at, &name, 0, 0);
                    self.view.select_marker(i);
                    self.refresh_arrangement(ui);
                }
            }
            return;
        }
        let (g, edited) = MarkerGesture::press(
            &self.arrangement,
            &mut self.session.project,
            &mut self.view,
            x,
            snap_bypass,
            point_tool,
            name,
            plain,
        );
        self.arrangement.marker_gesture = g;
        if edited {
            self.refresh_arrangement(ui);
        } else {
            self.show_arrangement(ui);
        }
    }

    pub(crate) fn marker_drag(&mut self, ui: &mut Ui, x: f32, command: bool) {
        if let Some(mut g) = self.arrangement.marker_gesture.take() {
            g.drag_to(
                &self.arrangement,
                &self.session.project,
                &self.view,
                x,
                command,
            );
            self.arrangement.marker_gesture = Some(g);
            self.show_arrangement(ui);
        }
    }

    pub(crate) fn marker_release(&mut self, ui: &mut Ui, command: bool) {
        let Some(g) = self.arrangement.marker_gesture.take() else {
            return;
        };
        match g.release(
            &self.arrangement,
            &mut self.session.project,
            &mut self.view,
            command,
        ) {
            MarkerRelease::Edited => self.refresh_arrangement(ui),
            MarkerRelease::Locate(at) => {
                self.locate(ui, at);
                self.show_arrangement(ui);
            }
            MarkerRelease::Rename(i) => {
                self.show_arrangement(ui);
                self.open_marker_name(ui, i);
            }
            MarkerRelease::Nothing => self.show_arrangement(ui),
        }
    }

    /// The tempo map changed: every position on the timeline with it.
    pub(super) fn after_tempo_edit(&mut self, ui: &mut Ui) {
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(ui);
    }
}
