//! The arrangement panel (the view half of the C++ `ArrangementPanel`): the frozen-pane grid of the
//! ruler over the lanes and the header column beside them, with a scroll bar on each axis. It shows
//! what `zonus-app-core::arrangement` says and turns what its strips and bars report into
//! `ArrangementEvent`s; scrolling and zooming are the app's.

use zonus_app_core::arrangement::{
    Arrangement, HeaderMeter, HeadersScene, LanesScene, RULER_HEIGHT, RulerScene,
};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::view_state::ViewState;
use zonus_ui::taffy::{self, prelude::*};
use zonus_ui::{
    Action, Axis, Container, ScrollBar, ScrollBarAction, Size, Ui, WidgetId, WidgetState,
    tokens as ui_tokens,
};

use crate::arrangement_column_grip::ColumnGrip;
use crate::arrangement_envelopes::{EnvelopeHeaders, Envelopes};
use crate::arrangement_headers::HeaderMeters;
pub use crate::arrangement_headers::Headers;
pub use crate::arrangement_strips::{ArrangementAction, FileDropAction, Playhead};
use crate::arrangement_strips::{Lanes, Ruler, Stack};
use crate::arrangement_timeline::{Caption, MarkerLane, TempoLane};
use crate::icons::IconStore;
use crate::theme::tokens as t;
use zonus_app_core::arrangement_envelopes::{EnvelopeHeader, EnvelopesScene};
use zonus_app_core::arrangement_lanes::{MarkerScene, TempoScene};

/// What the panel asks of the app.
#[derive(Clone, Debug, PartialEq)]
pub enum ArrangementEvent {
    /// A strip reported something.
    Strip(ArrangementAction),
    /// The name field over a clip or a track was committed or cancelled.
    Name(crate::name_field::NameAction),
    /// Files from the OS over the lanes.
    Files(FileDropAction),
    /// A bar was dragged or paged to this content offset.
    ScrollX(f32),
    ScrollY(f32),
    /// The horizontal bar's ends were dragged: a zoom holding the start or the end still.
    ZoomBar {
        factor: f64,
        anchor_start: bool,
    },
}

pub struct ArrangementPanel {
    /// The commands' icons its menus show beside their names.
    pub menu_icons: crate::icons::MenuIcons,
    pub ruler: WidgetId,
    /// The corner above the header column: the track layout, the hidden tracks.
    pub corner: WidgetId,
    pub headers: WidgetId,
    pub lanes: WidgetId,
    hbar: WidgetId,
    vbar: WidgetId,
    /// The playhead's layers over the ruler and over the lanes.
    playheads: [WidgetId; 2],
    /// The meters' layer over the header column.
    meters: WidgetId,
    /// The envelopes' layers: the bands over the lanes' clips, their blocks over the headers.
    pub envelopes: WidgetId,
    envelope_headers: WidgetId,
    /// The tempo lane, the marker lane (when shown), and the playhead's layers over them.
    pub tempo: WidgetId,
    pub markers: Option<WidgetId>,
    lane_heads: Vec<WidgetId>,
    /// The marker lane's row and the bar under it, hidden together, and its height.
    marker_rows: Option<(WidgetId, WidgetId, f32)>,
    /// The spectrograms' pictures, registered as images.
    spectro: std::cell::RefCell<crate::spectro_images::SpectroImages>,
    /// What is as wide as the header column, one per row, and the grip along its edge.
    column: Vec<WidgetId>,
    pub column_grip: WidgetId,
}

/// How tall the strips under the ruler are (`ui.json`'s `tempoLaneHeight`, `markerLaneHeight`),
/// whether the marker lane shows (View > Markers puts it away and back), and the header column's
/// width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineStrips {
    pub tempo: f32,
    pub markers: f32,
    pub markers_shown: bool,
    pub header_width: f32,
}

/// The bar under each strip, which will resize it.
const STRIP_BAR: f32 = 6.0;

pub(crate) fn fixed(w: Dimension, h: Dimension) -> Style {
    Style {
        size: taffy::Size {
            width: w,
            height: h,
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// What stands in the header column, in any row.
fn column_style(width: f32) -> Style {
    fixed(length(width), percent(1.0))
}

pub(crate) fn grow_row(height: Option<f32>) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        flex_grow: if height.is_none() { 1.0 } else { 0.0 },
        flex_shrink: if height.is_none() { 1.0 } else { 0.0 },
        flex_basis: height.map_or(length(0.0), length),
        size: taffy::Size {
            width: auto(),
            height: height.map_or(auto(), length),
        },
        ..Style::DEFAULT
    }
}

pub(crate) fn grow() -> Style {
    Style {
        flex_grow: 1.0,
        flex_shrink: 1.0,
        flex_basis: length(0.0),
        ..Style::DEFAULT
    }
}

impl ArrangementPanel {
    /// The panel inside `parent`, which becomes a flex column; its icons from `icons`.
    pub fn build(
        ui: &mut Ui,
        parent: WidgetId,
        icons: &mut IconStore,
        strips: TimelineStrips,
    ) -> Option<Self> {
        let folds = ["svg:fold-expanded", "svg:fold-small", "svg:fold-collapsed"]
            .map(|k| icons.image(ui, k));
        let bar = ui
            .theme()
            .metric(ui_tokens::SCROLL_SIZE, WidgetState::default())
            .max(8.0);
        let rows = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            ..Style::DEFAULT
        };
        ui.set_style(parent, rows.clone());
        // The rows, and over all of them the grip of the header column.
        let layers = ui.add_child_styled(parent, Stack, grow())?;
        let parent = ui.add_child_styled(layers, Container::new(), rows)?;
        let column_grip = ui.add_child(layers, ColumnGrip::new(strips.header_width))?;
        let column_style = || column_style(strips.header_width);
        let mut column = Vec::new();
        let top = ui.add_child_styled(parent, Container::new(), grow_row(Some(RULER_HEIGHT)))?;
        let corner = ui.add_child_styled(
            top,
            crate::arrangement_corner::TracksCorner::default(),
            column_style(),
        )?;
        column.push(corner);
        let ruler_stack = ui.add_child_styled(top, Stack, grow())?;
        let ruler = ui.add_child(ruler_stack, Ruler::default())?;
        let ruler_head = ui.add_child(ruler_stack, Playhead::default())?;
        ui.add_child_styled(
            top,
            Container::with_background(t::RULER),
            fixed(length(bar), percent(1.0)),
        );

        // The strips under the ruler, each beside its caption and over a bar.
        let mut lane_heads = Vec::new();
        let mut strip = |ui: &mut Ui,
                         caption: &'static str,
                         height: f32|
         -> Option<(WidgetId, WidgetId, WidgetId)> {
            let row = ui.add_child_styled(parent, Container::new(), grow_row(Some(height)))?;
            column.push(ui.add_child_styled(row, Caption::new(caption), column_style())?);
            let stack = ui.add_child_styled(row, Stack, grow())?;
            let lane = if caption == "Tempo" {
                ui.add_child(stack, TempoLane::default())?
            } else {
                ui.add_child(stack, MarkerLane::default())?
            };
            lane_heads.push(ui.add_child(stack, Playhead::default())?);
            ui.add_child_styled(
                row,
                Container::with_background(t::LANE),
                fixed(length(bar), percent(1.0)),
            );
            // The bar under it, which the playhead crosses too: a line broken at every strip
            // reads as several lines.
            let under = ui.add_child_styled(parent, Container::new(), grow_row(Some(STRIP_BAR)))?;
            column.push(ui.add_child_styled(
                under,
                Container::with_background(t::RULER),
                column_style(),
            )?);
            let under_stack = ui.add_child_styled(under, Stack, grow())?;
            ui.add_child(under_stack, Container::with_background(t::RULER))?;
            lane_heads.push(ui.add_child(under_stack, Playhead::default())?);
            ui.add_child_styled(
                under,
                Container::with_background(t::RULER),
                fixed(length(bar), percent(1.0)),
            );
            Some((lane, row, under))
        };
        let (markers, row, under) = strip(ui, "Markers", strips.markers)?;
        let (tempo, ..) = strip(ui, "Tempo", strips.tempo)?;

        let middle = ui.add_child_styled(parent, Container::new(), grow_row(None))?;
        let headers_stack = ui.add_child_styled(middle, Stack, column_style())?;
        column.push(headers_stack);
        let headers = ui.add_child(headers_stack, Headers::new(folds))?;
        let envelope_headers = ui.add_child(headers_stack, EnvelopeHeaders::default())?;
        let meters = ui.add_child(headers_stack, HeaderMeters::default())?;
        let lanes_stack = ui.add_child_styled(middle, Stack, grow())?;
        let loop_icon = icons.image(ui, "svg:repeat");
        let lanes = ui.add_child(lanes_stack, Lanes::new(loop_icon))?;
        let envelopes = ui.add_child(lanes_stack, Envelopes::default())?;
        let lanes_head = ui.add_child(lanes_stack, Playhead::default())?;
        let vbar = ui.add_child_styled(
            middle,
            ScrollBar::new(Axis::Vertical),
            fixed(length(bar), percent(1.0)),
        )?;

        let bottom = ui.add_child_styled(parent, Container::new(), grow_row(Some(bar)))?;
        column.push(ui.add_child_styled(
            bottom,
            Container::with_background(t::HEADER),
            column_style(),
        )?);
        let hbar = ui.add_child_styled(
            bottom,
            ScrollBar::new(Axis::Horizontal).with_zoom_grips(),
            grow(),
        )?;
        ui.add_child_styled(
            bottom,
            Container::with_background(t::HEADER),
            fixed(length(bar), percent(1.0)),
        );
        Some(Self {
            menu_icons: Default::default(),
            ruler,
            corner,
            headers,
            lanes,
            hbar,
            vbar,
            playheads: [ruler_head, lanes_head],
            meters,
            envelopes,
            envelope_headers,
            tempo,
            markers: Some(markers),
            lane_heads,
            marker_rows: Some((row, under, strips.markers)),
            spectro: Default::default(),
            column,
            column_grip,
        })
        .inspect(|p| p.set_markers_shown(ui, strips.markers_shown))
    }

    /// The header column `width` px wide, in every row; the lanes take the rest.
    pub fn set_header_width(&self, ui: &mut Ui, width: f32) {
        for id in &self.column {
            ui.set_style(*id, column_style(width));
        }
        ui.with_widget::<ColumnGrip, _>(self.column_grip, |w, ctx| w.set_width(ctx, width));
    }

    /// The marker lane and the bar under it shown, or put away (View > Markers).
    pub fn set_markers_shown(&self, ui: &mut Ui, shown: bool) {
        let Some((row, under, h)) = self.marker_rows else {
            return;
        };
        for (id, height) in [(row, h), (under, STRIP_BAR)] {
            let mut style = grow_row(Some(height));
            if !shown {
                style.display = Display::None;
            }
            ui.set_style(id, style);
        }
    }

    /// The header column alone: what the envelopes move while the transport rolls.
    pub fn show_headers(&self, ui: &mut Ui, headers: HeadersScene) {
        ui.with_widget::<Headers, _>(self.headers, |w, ctx| w.set_scene(ctx, headers));
    }

    /// The preset dropped on the header column, taken.
    pub fn take_header_preset(
        &self,
        ui: &mut Ui,
    ) -> Option<zonus_app_core::preset_drag::PresetDrag> {
        ui.with_widget::<Headers, _>(self.headers, |w, _| w.take_dropped())
            .flatten()
    }

    /// Shows the arrangement's scenes and its scroll on the bars.
    pub fn show(
        &self,
        ui: &mut Ui,
        arrangement: &Arrangement,
        view: &ViewState,
        ruler: RulerScene,
        headers: HeadersScene,
        lanes: LanesScene,
    ) {
        ui.with_widget::<Ruler, _>(self.ruler, |w, ctx| w.set_scene(ctx, ruler));
        ui.with_widget::<Headers, _>(self.headers, |w, ctx| w.set_scene(ctx, headers));
        let images = self.spectro.borrow_mut().update(ui, &lanes);
        ui.with_widget::<Lanes, _>(self.lanes, |w, ctx| w.set_scene(ctx, lanes, images));
        let (cw, ch) = (
            arrangement.content_width(view) as f32,
            arrangement.content_height() as f32,
        );
        let (vw, vh) = (arrangement.width as f32, arrangement.height as f32);
        let (x, y) = (arrangement.scroll_x as f32, arrangement.scroll_y as f32);
        ui.with_widget::<ScrollBar, _>(self.hbar, |b, ctx| b.set_metrics(ctx, cw, vw, x));
        ui.with_widget::<ScrollBar, _>(self.vbar, |b, ctx| b.set_metrics(ctx, ch, vh, y));
    }

    /// The playhead at the strips' x, None while it is off screen, in the record colour while
    /// recording: only its layers are drawn.
    pub fn show_playhead(&self, ui: &mut Ui, x: Option<f32>, recording: bool) {
        for id in self.playheads.iter().chain(&self.lane_heads) {
            ui.with_widget::<Playhead, _>(*id, |w, ctx| w.set_x(ctx, x, recording));
        }
    }

    /// The layers the playhead and the mouse line are drawn on, the ruler's first.
    pub fn playhead_layers(&self) -> Vec<WidgetId> {
        self.playheads
            .iter()
            .chain(&self.lane_heads)
            .copied()
            .collect()
    }

    /// The mouse line at viewport x, or none: from the top of the ruler down, on every layer the
    /// playhead is drawn on.
    pub fn show_mouse_line(&self, ui: &mut Ui, x: Option<f32>) {
        for id in self.playheads.iter().chain(&self.lane_heads) {
            ui.with_widget::<Playhead, _>(*id, |w, ctx| w.set_mouse_x(ctx, x));
        }
    }

    /// The tempo lane and the marker lane.
    pub fn show_timeline(&self, ui: &mut Ui, tempo: TempoScene, markers: MarkerScene) {
        ui.with_widget::<TempoLane, _>(self.tempo, |w, ctx| w.set_scene(ctx, tempo));
        if let Some(m) = self.markers {
            ui.with_widget::<MarkerLane, _>(m, |w, ctx| w.set_scene(ctx, markers));
        }
    }

    /// The automation envelopes on screen and their header blocks.
    pub fn show_envelopes(&self, ui: &mut Ui, scene: EnvelopesScene, blocks: Vec<EnvelopeHeader>) {
        ui.with_widget::<Envelopes, _>(self.envelopes, |w, ctx| w.set_scene(ctx, scene));
        ui.with_widget::<EnvelopeHeaders, _>(self.envelope_headers, |w, ctx| {
            w.set_blocks(ctx, blocks)
        });
    }

    /// The envelope over the clips whose name plate is at the lanes' point (x, y).
    pub fn overlay_label_at(
        &self,
        ui: &mut Ui,
        x: f32,
        y: f32,
    ) -> Option<zonus_app_core::arrangement::Uuid> {
        ui.with_widget::<Envelopes, _>(self.envelopes, |w, _| {
            w.label_at(zonus_ui::Point::new(x, y))
        })
        .flatten()
    }

    /// A recording's blocks as they grow; empty when none runs.
    pub fn show_live_record(
        &self,
        ui: &mut Ui,
        blocks: Vec<zonus_app_core::record_live::LiveBlock>,
    ) {
        ui.with_widget::<Lanes, _>(self.lanes, |w, ctx| w.set_live(ctx, blocks));
    }

    /// The header meters as they read now: only their layer is drawn.
    pub fn show_meters(&self, ui: &mut Ui, meters: Vec<HeaderMeter>) {
        ui.with_widget::<HeaderMeters, _>(self.meters, |w, ctx| w.set_meters(ctx, meters));
    }

    /// What `action` asks of the arrangement, if it is the panel's.
    pub fn on_action(&self, action: &Action) -> Option<ArrangementEvent> {
        if let Some(a) = action.get::<ArrangementAction>() {
            return Some(ArrangementEvent::Strip(*a));
        }
        if let Some(n) = action.get::<crate::name_field::NameAction>() {
            return Some(ArrangementEvent::Name(n.clone()));
        }
        if let Some(f) = action.get::<FileDropAction>() {
            return Some(ArrangementEvent::Files(f.clone()));
        }
        let bar = action.get::<ScrollBarAction>()?;
        match (*bar, action.source) {
            (ScrollBarAction::Scrolled(o), s) if s == self.hbar => {
                Some(ArrangementEvent::ScrollX(o))
            }
            (ScrollBarAction::Scrolled(o), s) if s == self.vbar => {
                Some(ArrangementEvent::ScrollY(o))
            }
            (
                ScrollBarAction::Zoom {
                    factor,
                    anchor_start,
                },
                s,
            ) if s == self.hbar => Some(ArrangementEvent::ZoomBar {
                factor,
                anchor_start,
            }),
            _ => None,
        }
    }

    /// A header column menu at the column's point (x, y).
    /// Opens `list` as a popup under `pad` (the header column's coordinates), owned by the column.
    pub fn open_send_list(
        &self,
        ui: &mut Ui,
        list: zonus_app_core::send_list::SendList,
        pad: zonus_ui::Rect,
    ) -> Option<WidgetId> {
        let origin = ui.rect(self.headers)?.origin();
        let popup = ui.open_popup(
            self.headers,
            crate::send_list::SendListPopup::default(),
            pad.translate(origin),
            zonus_ui::Placement::Below,
        )?;
        self.set_send_list(ui, popup, list);
        Some(popup)
    }

    /// The open list `popup` shows `list` now.
    pub fn set_send_list(
        &self,
        ui: &mut Ui,
        popup: WidgetId,
        list: zonus_app_core::send_list::SendList,
    ) {
        ui.with_widget::<crate::send_list::SendListPopup, _>(popup, |w, ctx| w.set_list(ctx, list));
    }

    /// The open list's add menu.
    pub fn show_send_list_menu(
        &self,
        ui: &mut Ui,
        popup: WidgetId,
        rows: &[zonus_app_core::menu_rows::MenuRow],
    ) {
        ui.with_widget::<crate::send_list::SendListPopup, _>(popup, |w, ctx| {
            w.show_menu(ctx, rows, &self.menu_icons)
        });
    }

    pub fn show_headers_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        x: f32,
        y: f32,
    ) {
        ui.with_widget::<Headers, _>(self.headers, |w, ctx| {
            w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
        });
    }

    /// The cursor over the header column: what a press there would do.
    pub fn set_headers_cursor(&self, ui: &mut Ui, cursor: Option<zonus_ui::CursorIcon>) {
        ui.with_widget::<Headers, _>(self.headers, |w, ctx| w.set_cursor(ctx, cursor));
    }

    /// The cursor over the ruler.
    pub fn set_ruler_cursor(&self, ui: &mut Ui, cursor: Option<zonus_ui::CursorIcon>) {
        ui.with_widget::<Ruler, _>(self.ruler, |w, ctx| w.set_cursor(ctx, cursor));
    }

    /// The cursor over the lanes: what a press there would do.
    pub fn set_lanes_cursor(&self, ui: &mut Ui, cursor: Option<zonus_ui::CursorIcon>) {
        ui.with_widget::<Lanes, _>(self.lanes, |w, ctx| w.set_cursor(ctx, cursor));
    }

    /// The cursor over the tempo lane.
    pub fn set_tempo_cursor(&self, ui: &mut Ui, cursor: Option<zonus_ui::CursorIcon>) {
        ui.with_widget::<TempoLane, _>(self.tempo, |w, ctx| w.set_cursor(ctx, cursor));
    }

    /// The cursor over the marker lane.
    pub fn set_marker_cursor(&self, ui: &mut Ui, cursor: Option<zonus_ui::CursorIcon>) {
        if let Some(m) = self.markers {
            ui.with_widget::<MarkerLane, _>(m, |w, ctx| w.set_cursor(ctx, cursor));
        }
    }

    /// What the corner above the header column shows.
    pub fn set_corner(&self, ui: &mut Ui, corner: zonus_app_core::tracks_corner::Corner) {
        use crate::arrangement_corner::TracksCorner;
        ui.with_widget::<TracksCorner, _>(self.corner, |w, ctx| w.set_corner(ctx, corner));
    }

    /// The corner's layout menu, at its point (x, y).
    pub fn show_corner_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::clip_menu::MenuRow],
        x: f32,
        y: f32,
    ) {
        use crate::arrangement_corner::TracksCorner;
        ui.with_widget::<TracksCorner, _>(self.corner, |w, ctx| {
            w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
        });
    }

    /// The field over the corner's layout caption, holding `text`.
    pub fn open_corner_name(&self, ui: &mut Ui, text: &str) {
        use crate::arrangement_corner::TracksCorner;
        ui.with_widget::<TracksCorner, _>(self.corner, |w, ctx| w.open_name(ctx, text));
    }

    /// The lanes' context menu, at the strip's point (x, y).
    pub fn show_lanes_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::clip_menu::MenuRow],
        x: f32,
        y: f32,
    ) {
        ui.with_widget::<Lanes, _>(self.lanes, |w, ctx| {
            w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
        });
    }

    /// Where comp `index`'s chip of `comp` is in the lanes strip: x, y, w, h.
    pub fn chip_rect(
        &self,
        ui: &mut Ui,
        comp: zonus_app_core::arrangement::Uuid,
        index: i32,
    ) -> Option<(f32, f32, f32, f32)> {
        ui.with_widget::<Lanes, _>(self.lanes, |w, _| w.chip_rect(comp, index))
            .flatten()
            .map(|r| (r.x, r.y, r.w, r.h))
    }

    /// The field in the lanes strip at `rect`: a clip's name, an envelope point's value.
    pub fn open_lanes_field(&self, ui: &mut Ui, rect: (f32, f32, f32, f32), text: &str) {
        let r = zonus_ui::Rect::new(rect.0, rect.1, rect.2, rect.3);
        ui.with_widget::<Lanes, _>(self.lanes, |w, ctx| w.open_name(ctx, r, text));
    }

    /// The name field over a track's name, at `rect` in the header column.
    pub fn open_track_name(&self, ui: &mut Ui, rect: (f32, f32, f32, f32), text: &str) {
        let r = zonus_ui::Rect::new(rect.0, rect.1, rect.2, rect.3);
        ui.with_widget::<Headers, _>(self.headers, |w, ctx| w.open_name(ctx, r, text));
    }

    /// The field over a tempo point's BPM, at `rect` in the tempo lane.
    pub fn open_tempo_bpm(&self, ui: &mut Ui, rect: (f32, f32, f32, f32), text: &str) {
        let r = zonus_ui::Rect::new(rect.0, rect.1, rect.2, rect.3);
        ui.with_widget::<TempoLane, _>(self.tempo, |w, ctx| w.open_name(ctx, r, text));
    }

    /// The ruler's menu at its point (x, y): a bar's meter.
    pub fn show_ruler_menu(&self, ui: &mut Ui, rows: &[MenuRow], x: f32, y: f32) {
        ui.with_widget::<Ruler, _>(self.ruler, |w, ctx| {
            w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
        });
    }

    /// The field over a bar's signature, at `rect` in the ruler.
    pub fn open_ruler_field(&self, ui: &mut Ui, rect: (f32, f32, f32, f32), text: &str) {
        let r = zonus_ui::Rect::new(rect.0, rect.1, rect.2, rect.3);
        ui.with_widget::<Ruler, _>(self.ruler, |w, ctx| w.open_name(ctx, r, text));
    }

    /// The tempo lane's menu at its point (x, y).
    pub fn show_tempo_menu(&self, ui: &mut Ui, rows: &[MenuRow], x: f32, y: f32) {
        ui.with_widget::<TempoLane, _>(self.tempo, |w, ctx| {
            w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
        });
    }

    /// The marker lane's menu at its point x.
    pub fn show_marker_menu(&self, ui: &mut Ui, rows: &[MenuRow], x: f32) {
        if let Some(m) = self.markers {
            ui.with_widget::<MarkerLane, _>(m, |w, ctx| {
                w.show_menu(ctx, rows, zonus_ui::Point::new(x, 8.0), &self.menu_icons)
            });
        }
    }

    /// The field over a marker's name, at `rect` in the marker lane.
    pub fn open_marker_name(&self, ui: &mut Ui, rect: (f32, f32, f32, f32), text: &str) {
        let r = zonus_ui::Rect::new(rect.0, rect.1, rect.2, rect.3);
        if let Some(m) = self.markers {
            ui.with_widget::<MarkerLane, _>(m, |w, ctx| w.open_name(ctx, r, text));
        }
    }

    /// The open name field in the lanes, the header column or the marker lane closed, and what
    /// was typed in it; None when none is open. The app decides what becomes of the text: a name
    /// whose place moved keeps what was typed (C++ `keepNameEntryAnchored`).
    pub fn dismiss_name(&self, ui: &mut Ui) -> Option<String> {
        dismiss_in::<Lanes>(ui, self.lanes)
            .or_else(|| dismiss_in::<Headers>(ui, self.headers))
            .or_else(|| self.markers.and_then(|m| dismiss_in::<MarkerLane>(ui, m)))
    }

    /// The lanes strip's size, once it is laid out.
    pub fn lanes_size(&self, ui: &Ui) -> Option<Size> {
        ui.rect(self.lanes).map(|r| Size::new(r.w, r.h))
    }
}

/// `owner`'s open name field closed, and its text.
fn dismiss_in<T: zonus_ui::Widget + crate::name_field::NameOwner>(
    ui: &mut Ui,
    owner: WidgetId,
) -> Option<String> {
    let field = ui
        .with_widget::<T, _>(owner, |w, _| w.name_field().field())
        .flatten()?;
    let text = ui.with_widget::<zonus_ui::TextField, _>(field, |t, _| t.text())?;
    ui.with_widget::<T, _>(owner, |w, ctx| w.name_field().dismiss(ctx));
    Some(text)
}
