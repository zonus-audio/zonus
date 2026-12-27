//! The mixer's names in the app (C++ `MixerView::stripsMouseDrag`'s reorder, `beginRenameStrip`,
//! `renameNextStrip`, `typeLayoutName`): a strip's name dragged moves the strip -- the track itself
//! in the default layout, its entry in a named one; clicked on the track already selected alone, it
//! is typed over in place, and Tab goes on to the next strip's. A layout's name is typed over in the
//! header: a new layout's, or a rename.

use zonus_app_core::mixer::MixerSlot;
use zonus_app_core::mixer_reorder::{StripReorder, commit, rename_order};
use zonus_box::Uuid;
use zonus_ui::Ui;

use zonus_app_core::mixer_layouts::{LayoutTyping, name_slot};

use super::ZonusApp;
use super::mixer::MixerPress;

/// The narrowest a name's field is: a narrow strip leaves no room to type (C++ `minWidth`).
const NAME_FIELD_MIN_W: i32 = 110;

impl ZonusApp {
    /// The strips in the mixer's row (the master's column is not one), left to right.
    fn strip_rows(
        &self,
    ) -> Vec<(
        Uuid,
        zonus_app_core::geometry::Rect,
        zonus_app_core::geometry::Rect,
    )> {
        self.mixer
            .placed()
            .into_iter()
            .filter(|(s, _)| !s.master)
            .map(|(s, r)| (s.id, r.strip, r.name))
            .collect()
    }

    /// A press on `id`'s name at `x`: its move armed, not started.
    pub(crate) fn mixer_reorder_arm(&mut self, id: Uuid, x: f32, name: Option<Uuid>) {
        let Some(from) = self.strip_rows().iter().position(|(t, ..)| *t == id) else {
            return;
        };
        self.mixer.reorder = Some(StripReorder::arm(from, x.round() as i32));
        self.mixer_press = Some(MixerPress::Reorder { name });
    }

    /// The pointer moved to `x`, or let go there.
    pub(crate) fn mixer_reorder_move(
        &mut self,
        ui: &mut Ui,
        x: f32,
        name: Option<Uuid>,
        released: bool,
    ) {
        let Some(mut r) = self.mixer.reorder.take() else {
            return;
        };
        let rows = self.strip_rows();
        let rects: Vec<_> = rows.iter().map(|(_, s, _)| *s).collect();
        let changed = r.drag_to(x.round() as i32, &rects);
        if !released {
            self.mixer.reorder = Some(r);
            self.mixer_press = Some(MixerPress::Reorder { name });
            if changed {
                self.show_mixer(ui);
            }
            return;
        }
        let Some(to) = r.to else {
            // Never a drag: a click, and on the selected track's name it names it.
            if let Some(id) = name {
                self.open_strip_name(ui, id);
            }
            return;
        };
        let (Some(from), Some(to)) = (rows.get(r.from), rows.get(to)) else {
            return;
        };
        if commit(&mut self.session.project, from.0, to.0) {
            // A track moved restructures the tracks: the engine builds them again.
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(ui);
        } else {
            self.show_mixer(ui);
        }
    }

    /// The field over `id`'s name, holding it.
    pub(crate) fn open_strip_name(&mut self, ui: &mut Ui, id: Uuid) {
        let p = &self.session.project;
        if !p.caps(id).is_some_and(|c| c.can_be_renamed()) {
            return;
        }
        let Some((_, _, r)) = self.strip_rows().into_iter().find(|(t, ..)| *t == id) else {
            return;
        };
        if r.is_empty() {
            return;
        }
        let w = r.w.max(NAME_FIELD_MIN_W);
        let rect = zonus_ui::Rect::new(
            (r.x + (r.w - w) / 2) as f32,
            r.y as f32,
            w as f32,
            r.h as f32,
        );
        let name = p.track_name(id);
        self.mixer_typing = Some((id, MixerSlot::Name));
        if let Some(i) = self.main_view() {
            self.views[i].1.open_mixer_field(ui, rect, &name);
        }
    }

    /// `id`'s name typed: trimmed, and refused when empty, by the model.
    pub(crate) fn strip_named(&mut self, ui: &mut Ui, id: Uuid, text: &str) {
        self.session.project.set_track_name(id, text);
        self.mixer.named = Some(id);
        self.refresh_arrangement(ui);
    }

    /// Tab from `from`'s name: the next strip's, selected; the end is the end.
    pub(crate) fn strip_name_tab(&mut self, ui: &mut Ui, from: Uuid, forward: bool) {
        let order: Vec<Uuid> = self.strip_rows().into_iter().map(|(t, ..)| t).collect();
        let order = rename_order(&self.session.project, &order);
        let Some(next) = zonus_app_core::name_tab::step(&order, from, forward) else {
            return;
        };
        self.view.select_track(Some(next));
        self.refresh_arrangement(ui);
        self.open_strip_name(ui, next);
    }

    /// The field over the header's layout name, holding `text`, for `what`.
    pub(crate) fn open_layout_name(&mut self, ui: &mut Ui, what: LayoutTyping, text: &str) {
        let header = zonus_app_core::geometry::Rect::new(
            0,
            0,
            self.mixer.width,
            self.mixer.skin.metrics.header_h,
        );
        let r = name_slot(header);
        self.mixer.layout_typing = Some(what);
        self.mixer_typing = None;
        let rect = zonus_ui::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        if let Some(i) = self.main_view() {
            self.views[i].1.open_mixer_field(ui, rect, text);
        }
    }

    /// A press at (x, y) on a named layout's name in the header: typed over. False elsewhere.
    pub(crate) fn mixer_layout_name_press(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let header = zonus_app_core::geometry::Rect::new(
            0,
            0,
            self.mixer.width,
            self.mixer.skin.metrics.header_h,
        );
        let (active, named) = zonus_app_core::mixer_layouts::label(&self.session.project);
        if !named || !name_slot(header).contains(x as i32, y as i32) {
            return false;
        }
        self.open_layout_name(ui, LayoutTyping::Rename(active.clone()), &active);
        true
    }

    /// A layout's name typed: a new layout made and shown, or the active one renamed.
    pub(crate) fn layout_named(&mut self, ui: &mut Ui, what: &LayoutTyping, text: &str) {
        let selected = self.view.selected_track();
        zonus_app_core::mixer_layouts::typed(&mut self.session.project, what, text, selected);
        self.refresh_arrangement(ui);
    }
}
