//! The arrangement in the app: the panel's events carried out on `zonus-app-core::arrangement`, and
//! its scenes shown again when the project, the scroll, the zoom or the playhead changed.

use std::time::{Duration, Instant};

use zonus_app_core::arrangement::Arrangement;
use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::gestures::{Held, Wheel};
use zonus_app_core::keymap_defaults::role;
use zonus_app_core::keys::Mods;
use zonus_app_core::lane_resize::{self, LaneResize};
use zonus_app_core::param_gesture::{GestureStep, ParamGesture};
use zonus_app_core::strip_math::{dragged_pan, fader_range, fader_top_gain};
use zonus_app_core::track_drop;
use zonus_app_core::track_slots::{Rect as SlotRect, Slot};
use zonus_app_ui::arrangement::{ArrangementAction, ArrangementEvent};
use zonus_box::Uuid;
use zonus_model::schema::key;
use zonus_ui::Ui;

use super::{Host, ZonusApp};

/// How often the audio of zoomed-in waveforms is looked for while it is being read.
const WAVE_DETAIL_POLL: Duration = Duration::from_millis(16);

impl ZonusApp {
    pub(crate) fn main_arrangement(&self) -> Option<&zonus_app_ui::arrangement::ArrangementPanel> {
        let i = self.main_view()?;
        self.views[i].1.arrangement.as_ref()
    }

    fn rate(&self) -> f64 {
        self.audio.transport().sample_rate().max(1.0)
    }

    /// Where the playhead is: within a tick, where it was when the tick began, so the follow
    /// scrolls and the playhead is drawn from one position. Read twice, the transport moves a
    /// block between them, and at a close zoom that block is pixels: the playhead hopped.
    pub(super) fn playhead_seconds(&self) -> f64 {
        self.tick_playhead
            .unwrap_or_else(|| self.audio.transport().position() as f64 / self.rate())
    }

    fn loop_seconds(&self) -> Option<(f64, f64)> {
        let t = self.audio.transport();
        t.is_looping().then(|| {
            let r = self.rate();
            (t.loop_start() as f64 / r, t.loop_end() as f64 / r)
        })
    }

    /// The project changed: the arrangement's snapshot of it again, and the view.
    pub(crate) fn refresh_arrangement(&mut self, ui: &mut Ui) {
        self.view.set_meter_map(self.session.project.meter_map());
        let shown = self.model.settings.automation_lane_visible;
        self.arrangement.set_envelopes_shown(&self.view, shown);
        let rows = self.model.settings.take_row_height;
        self.arrangement.set_take_row_base(&self.view, rows);
        let width = self.model.settings.track_header_width;
        self.arrangement.set_header_width(width);
        self.arrangement.refresh(&self.session.project, &self.view);
        self.arrangement.set_media_sources(self.media_sources());
        self.arrangement.lost = (self.lost_all().into_iter())
            .filter(|(_, l)| l.total() > 0)
            .map(|(t, l)| (t, l.total(), l.why))
            .collect();
        self.arrangement.missing = self.missing_devices();
        self.show_arrangement(ui);
        self.refresh_mixer(ui);
    }

    /// The sources the engine opened for the project's media, by name: a waveform zoomed finer
    /// than its summary reads them (C++ read the clip's own stream).
    fn media_sources(
        &self,
    ) -> std::collections::HashMap<String, zonus_media::source::AudioSourcePtr> {
        let p = &self.session.project;
        let names: std::collections::BTreeSet<String> = (p.graph().all_boxes())
            .filter(|b| b.has(zonus_model::schema::key::MEDIA))
            .map(|b| b.get(zonus_model::schema::key::MEDIA).to_text())
            .filter(|n| !n.is_empty())
            .collect();
        names
            .into_iter()
            .filter_map(|n| Some((n.clone(), self.audio.handle.kept_source(p, &n)?)))
            .collect()
    }

    /// Once a frame: the audio read for waveforms zoomed finer than their summaries, drawn. When to
    /// look again: soon while more is being read.
    pub(crate) fn poll_wave_detail(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let (arrived, mut more) = self.arrangement.poll_wave_detail();
        if arrived {
            self.show_arrangement(ui);
            // That paint may have asked for more.
            more = true;
        }
        more.then_some(now + WAVE_DETAIL_POLL)
    }

    /// The same until all of it is drawn: for a picture taken once.
    pub(crate) fn finish_wave_detail(&mut self, ui: &mut Ui) {
        while self.poll_wave_detail(ui, Instant::now()).is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The devices this machine could not make, by track, as the engine reports them: the FX
    /// pads' dots and tooltips, in the headers and on the strips.
    pub(crate) fn missing_devices(&mut self) -> Vec<(Uuid, String)> {
        (self.audio.handle.devices_mut())
            .map(|set| {
                (set.missing().into_iter())
                    .map(|m| (m.track, m.name))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every track's channels that do not arrive, from what the engine reports of it
    /// (`route_facts`): the headers' markers and the matrix's rows.
    pub(crate) fn lost_all(&self) -> Vec<(Uuid, zonus_app_core::channel_routes::LostChannels)> {
        let p = &self.session.project;
        (p.tracks().into_iter())
            .map(|t| {
                let facts = self.route_facts(t);
                (
                    t,
                    zonus_app_core::channel_routes::lost_channels(p, t, &facts),
                )
            })
            .collect()
    }

    /// Every strip and both bars, from the arrangement as it is now.
    pub(crate) fn show_arrangement(&mut self, ui: &mut Ui) {
        let Some(i) = self.main_view() else {
            return;
        };
        let looped = self.loop_seconds();
        let (loop_span, punch_span) = (self.looped_samples(), self.punch_samples());
        let playhead = self.snap_playhead();
        let a = &mut self.arrangement;
        let ruler = a.ruler(&self.view, looped);
        let headers = a.headers(&self.view);
        let mut lanes = a.lanes_scene(&self.session.project, &self.view);
        lanes.loop_band = a.region_band(&self.session.project, &self.view, loop_span);
        lanes.punch_band = a.region_band(&self.session.project, &self.view, punch_span);
        lanes.drop_outline = a.file_drop_outline(&self.session.project, &self.view, playhead);
        let tempo_h = self.model.settings.tempo_lane_height.clamp(24, 160) as f32;
        let tempo = a.tempo_scene(&self.session.project, &self.view, tempo_h);
        let markers = a.marker_scene(&self.session.project, &self.view);
        let (envelopes, blocks) = a.envelopes(&self.session.project, &self.view);
        if let Some(panel) = self.views[i].1.arrangement.as_ref() {
            panel.show(ui, a, &self.view, ruler, headers, lanes);
            panel.show_timeline(ui, tempo, markers);
            panel.show_envelopes(ui, envelopes, blocks);
        }
        self.keep_name_anchored(ui);
        self.show_corner(ui);
        self.show_playhead(ui);
        self.show_tempo_table(ui);
        self.show_mixer(ui);
        self.show_piano_roll(ui);
        self.show_event_list(ui);
        self.follow_fx(ui);
        // What the lanes' paint found missing in the spectral analysis.
        self.queue_spectral();
    }

    /// The meters read and decayed once more and shown; true while any of them still moves (a
    /// stopped transport leaves the bars falling for a moment).
    pub(crate) fn update_meters(&mut self, ui: &mut Ui) -> bool {
        let infos = self.audio.handle.track_infos();
        let sources: Vec<_> = infos
            .iter()
            .map(|t| zonus_app_core::metering_state::TrackMeterSource {
                id: t.box_id,
                params: &t.params,
                gain_reduction_db: None,
            })
            .collect();
        // The device's input and the program's output (after the master's fader, before the click):
        // the toolbar's IN and OUT.
        let live = self.audio.handle.live();
        self.metering
            .update(live.input_meter(), live.output_meter(), &sources, None);
        self.follow_envelopes(ui);
        let meters = self.arrangement.header_meters(&self.metering);
        let moving = meters
            .iter()
            .any(|m| m.midi || m.bars.iter().any(|(n, _)| *n > 0.0));
        if let Some(panel) = self.main_arrangement() {
            panel.show_meters(ui, meters);
        }
        self.show_mixer(ui);
        moving
    }

    /// The values the envelopes play the tracks' controls at, from the engine: the headers and the
    /// mixer show them while they move (C++ `refreshAutomatedControls`). Only a change redraws.
    fn follow_envelopes(&mut self, ui: &mut Ui) {
        use zonus_app_core::track_layout::Automated;
        let read =
            |v: &zonus_engine::track_params::AutomatedValue| v.is_active().then(|| v.end_value());
        let now: Vec<(Uuid, Automated)> = self
            .audio
            .handle
            .track_infos()
            .iter()
            .map(|t| {
                let p = &t.params;
                let a = Automated {
                    gain: read(&p.auto_gain),
                    pan: read(&p.auto_pan),
                    // The mute envelope resolves to a gain factor: 0 muted, 1 open.
                    muted: read(&p.auto_mute).map(|f| f < 0.5),
                };
                (t.box_id, a)
            })
            .filter(|(_, a)| *a != Automated::default())
            .collect();
        if now == self.arrangement.automated {
            return;
        }
        let silenced = self.arrangement.silenced();
        self.arrangement.automated = now.clone();
        self.mixer.automated = now;
        // A mute envelope greys the lanes too; anything else moves only the controls.
        if self.arrangement.silenced() != silenced {
            return self.show_arrangement(ui);
        }
        let headers = self.arrangement.headers(&self.view);
        if let Some(panel) = self.main_arrangement() {
            panel.show_headers(ui, headers);
        }
        self.show_mixer(ui);
    }

    /// The playhead moved: only its layers.
    pub(crate) fn show_playhead(&self, ui: &mut Ui) {
        let Some(panel) = self.main_arrangement() else {
            return;
        };
        let x = self
            .arrangement
            .on_screen(&self.view, self.playhead_seconds());
        panel.show_playhead(ui, x, self.recording());
    }

    pub(crate) fn arrangement_event(&mut self, ui: &mut Ui, e: ArrangementEvent) {
        // The header column's grips come before its controls.
        match e {
            ArrangementEvent::Strip(ArrangementAction::HeaderPress { y, clicks, .. })
                if self.grip_press(ui, y, clicks) =>
            {
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderPress { x, y, .. })
                if self.add_button_press(ui, x, y) =>
            {
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderPress { x, y, .. })
                if self.envelope_block_press(ui, x, y) =>
            {
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::CornerContext { x, y }) => {
                return self.corner_context(ui, x, y);
            }
            ArrangementEvent::Strip(ArrangementAction::CornerMenu(id)) => {
                return self.corner_menu(ui, id);
            }
            ArrangementEvent::Strip(ArrangementAction::CornerPeek) => return self.corner_peek(ui),
            ArrangementEvent::Strip(ArrangementAction::HeaderContext { x, y }) => {
                self.header_context(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::SendList(e)) => {
                self.send_list_event(ui, e);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderMenu(id)) => {
                self.header_menu(ui, id);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::ColumnPress { x, clicks }) => {
                return self.column_press(ui, x, clicks);
            }
            ArrangementEvent::Strip(ArrangementAction::ColumnDrag { x }) => {
                return self.column_drag(ui, x);
            }
            ArrangementEvent::Strip(ArrangementAction::ColumnRelease) => {
                return self.column_release();
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderPresetOver(at)) => {
                self.header_preset_over(ui, at);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderPresetDrop { x, y }) => {
                self.header_preset_drop(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderDrag { y, .. }) => {
                if let Some(r) = self.lane_resize {
                    r.drag_to(&self.arrangement, &mut self.session.project, &self.view, y);
                    self.refresh_arrangement(ui);
                    return;
                }
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderRelease { .. })
                if self.lane_resize.take().is_some() =>
            {
                return;
            }
            _ => {}
        }
        let a: &mut Arrangement = &mut self.arrangement;
        let v = &mut self.view;
        let before_x = a.scroll_x;
        let mut manual_scroll = false;
        match e {
            ArrangementEvent::Strip(ArrangementAction::Resized(size)) => {
                a.set_size(v, f64::from(size.w), f64::from(size.h));
            }
            ArrangementEvent::Strip(ArrangementAction::Scroll { dx, dy }) => {
                let (x, y) = (a.scroll_x + f64::from(dx), a.scroll_y + f64::from(dy));
                a.scroll_to(v, x, y);
                manual_scroll = true;
            }
            ArrangementEvent::Strip(ArrangementAction::Wheel {
                dx,
                dy,
                zoom,
                x,
                y,
                mods,
            }) => match Held::new(&self.model.keymap, mods).wheel(dx, dy) {
                Wheel::ZoomV => a.zoom_y(v, zoom, f64::from(y)),
                Wheel::ZoomH => a.zoom_x(v, zoom, f64::from(x)),
                // A wheel turned down (negative) shows what is further down.
                Wheel::Scroll { dx, dy } => {
                    let (x, y) = (a.scroll_x - f64::from(dx), a.scroll_y - f64::from(dy));
                    a.scroll_to(v, x, y);
                    manual_scroll = true;
                }
            },
            ArrangementEvent::Strip(ArrangementAction::RulerPress { x, y, mods, clicks }) => {
                let h = self.held(mods);
                let (bypass, plain) = (h.is(role::SNAP_BYPASS), h.plain());
                self.ruler_press(ui, (x, y), bypass, plain, clicks);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::RulerDrag { x, mods }) => {
                self.ruler_drag(ui, x, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::RulerRelease { x, mods }) => {
                self.ruler_release(ui, x, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::RulerHover { x }) => {
                self.ruler_hover(ui, x);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LanePress { x, y, clicks, mods }) => {
                self.lane_press(ui, x, y, clicks, mods);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneDrag { x, y, mods }) => {
                self.clip_drag_copy(mods);
                self.lane_drag(ui, x, y, self.snap_bypass(mods));
                self.clip_drag_cursor(ui);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneModifiers { mods }) => {
                if self.clip_drag_copy(mods) {
                    self.show_arrangement(ui);
                }
                self.clip_drag_cursor(ui);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneRelease { mods, .. }) => {
                self.lane_release(ui, self.snap_bypass(mods));
                return;
            }
            // Taken by `actions`, where a drop can ask its questions.
            ArrangementEvent::Files(_) => return,
            // Taken before this match.
            ArrangementEvent::Strip(
                ArrangementAction::HeaderContext { .. }
                | ArrangementAction::CornerContext { .. }
                | ArrangementAction::CornerPeek
                | ArrangementAction::CornerMenu(_)
                | ArrangementAction::HeaderMenu(_)
                | ArrangementAction::ColumnPress { .. }
                | ArrangementAction::ColumnDrag { .. }
                | ArrangementAction::ColumnRelease
                | ArrangementAction::HeaderPresetOver(_)
                | ArrangementAction::HeaderPresetDrop { .. }
                | ArrangementAction::SendList(_),
            ) => return,
            ArrangementEvent::Strip(ArrangementAction::LaneContext { x, y }) => {
                self.lane_context(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TempoContext { x, y }) => {
                self.tempo_context(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::MarkerContext { x }) => {
                self.marker_context(ui, x);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TimelineMenu(id)) => {
                self.timeline_menu(ui, id);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TempoHover { x, y }) => {
                self.tempo_hover(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::MarkerHover { x }) => {
                self.marker_hover(ui, x);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TempoPress { x, y, clicks, mods }) => {
                let click = self.held(mods).lane_click();
                self.tempo_press(ui, x, y, clicks, click);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TempoDrag { x, y, mods }) => {
                self.tempo_drag(ui, x, y, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::TempoRelease { mods }) => {
                self.tempo_release(ui, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::MarkerPress {
                x,
                clicks,
                mods,
                name,
            }) => {
                let h = self.held(mods);
                let (bypass, point) = (h.is(role::SNAP_BYPASS), h.is(role::POINT_TOOL));
                let plain = h.plain();
                self.marker_press(ui, x, clicks, (bypass, point, plain), name);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::MarkerDrag { x, mods }) => {
                self.marker_drag(ui, x, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::MarkerRelease { mods }) => {
                self.marker_release(ui, self.snap_bypass(mods));
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::CompChipContext { comp, index, x, y }) => {
                self.chip_context(ui, comp, index, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::CompChip { comp, index }) => {
                self.comp_chip(ui, comp, index);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneMenu(id)) => {
                self.lane_menu(ui, id);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneHover { x, y }) => {
                self.arrangement.mouse_y = Some(y);
                self.set_mouse_line(ui, Some(x));
                self.lane_hover(ui, x, y);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::LaneLeave) => {
                self.arrangement.mouse_y = None;
                self.set_mouse_line(ui, None);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderHover { x, y }) => {
                use zonus_app_core::header_cursor::HeaderCursor as C;
                use zonus_ui::CursorIcon as I;
                let cursor = match self.arrangement.header_cursor(&self.view, x, y) {
                    C::Normal => None,
                    C::Hand => Some(I::Pointer),
                    C::Grab => Some(I::Grab),
                    C::Resize => Some(I::NsResize),
                    C::Text => Some(I::Text),
                };
                if let Some(panel) = self.main_arrangement() {
                    panel.set_headers_cursor(ui, cursor);
                }
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderPress { x, y, clicks, mods }) => {
                if self.routing_pad_press(ui, x, y) {
                    return;
                }
                if self.header_press(ui, x, y, clicks, mods) {
                    self.after_track_edit(ui);
                } else {
                    // A selection, a fold or a grab: the rows again (a fold changes the lanes).
                    self.refresh_arrangement(ui);
                }
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderDrag { x, y }) => {
                if self.cable_drag(ui, x, y) {
                    return;
                }
                self.header_value_drag(x, y);
                if self.header_drag.is_some() {
                    self.header_move(x, y, false);
                } else {
                    self.reorder_drag(x, y);
                }
                self.show_arrangement(ui);
                return;
            }
            ArrangementEvent::Strip(ArrangementAction::HeaderRelease { x, y, mods }) => {
                let pre_fader = self.held(mods).is(role::SEND_PRE_FADER);
                if self.cable_release(ui, x, y, pre_fader) {
                    return;
                }
                if self.header_drag.is_some() {
                    self.header_move(x, y, true);
                    self.after_track_edit(ui);
                } else if self.reorder_drop() {
                    // A move restructures the tracks: the engine builds them again.
                    if let Err(e) = self.adopt_engine() {
                        eprintln!("zonus: {e}");
                    }
                    self.refresh_arrangement(ui);
                } else {
                    self.show_arrangement(ui);
                    if let Some(id) = self.header_name.take() {
                        self.open_track_name(ui, id);
                    } else if let Some(v) = self.header_value.take() {
                        self.open_header_value(ui, v.track, v.value);
                    }
                }
                self.header_name = None;
                self.header_value = None;
                return;
            }
            ArrangementEvent::Name(n) => {
                self.name_done(ui, n);
                return;
            }
            ArrangementEvent::ScrollX(x) => {
                let y = a.scroll_y;
                a.scroll_to(v, f64::from(x), y);
                manual_scroll = true;
            }
            ArrangementEvent::ScrollY(y) => {
                let x = a.scroll_x;
                a.scroll_to(v, x, f64::from(y));
            }
            ArrangementEvent::ZoomBar {
                factor,
                anchor_start,
            } => {
                let anchor = if anchor_start { 0.0 } else { a.width };
                a.zoom_x(v, factor, anchor);
            }
        }
        if manual_scroll && a.scroll_x != before_x {
            self.suspend_playhead_follow();
        }
        self.show_arrangement(ui);
    }

    /// The View menu's zoom commands (C++ `perform`): around the view's centre, and back to 1:1.
    pub(crate) fn zoom_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        let (a, v) = (&mut self.arrangement, &mut self.view);
        match id {
            commands::ZOOM_IN_HORIZONTAL => a.zoom_x(v, 1.25, a.width / 2.0),
            commands::ZOOM_OUT_HORIZONTAL => a.zoom_x(v, 1.0 / 1.25, a.width / 2.0),
            commands::ZOOM_IN_VERTICAL => a.zoom_y(v, 1.25, a.height / 2.0),
            commands::ZOOM_OUT_VERTICAL => a.zoom_y(v, 1.0 / 1.25, a.height / 2.0),
            commands::ZOOM_RESET => a.zoom_reset(v),
            _ => return false,
        }
        self.show_arrangement(host.ui());
        true
    }

    /// A track's control was changed in its box: the engine hears it, the header shows it.
    pub(super) fn after_track_edit(&mut self, ui: &mut Ui) {
        self.audio.handle.apply_live_params(&self.session.project);
        self.refresh_arrangement(ui);
    }

    /// A press on a grip in the header column: a height drag, or on a double click the default
    /// height again. False off every grip.
    fn grip_press(&mut self, ui: &mut Ui, y: f32, clicks: u8) -> bool {
        let Some(grip) = self.arrangement.grip_at(&self.view, y) else {
            return false;
        };
        if clicks >= 2 {
            lane_resize::reset(&mut self.session.project, grip);
            self.lane_resize = None;
        } else {
            self.lane_resize = Some(LaneResize::press(
                &self.arrangement,
                &self.session.project,
                grip,
                y,
            ));
        }
        self.refresh_arrangement(ui);
        true
    }

    /// A press in the header column: a switch flips, a fader or a pan knob is grabbed (C++
    /// `handleSlotMouseDown`); a double click puts the fader at unity and the pan in the middle.
    /// True when the press edited the project; a grab only holds a live value until the release.
    fn header_press(&mut self, ui: &mut Ui, x: f32, y: f32, clicks: u8, mods: Mods) -> bool {
        let h = self.held(mods);
        let (toggle, range) = (h.is(role::SELECT_TOGGLE), h.is(role::SELECT_RANGE));
        let exclusive = h.is(role::SOLO_EXCLUSIVE);
        let Some((id, slot, rect)) = self
            .arrangement
            .slot_at(x, y)
            .filter(|(_, s, _)| *s != Slot::Name)
        else {
            self.body_press(x, y, clicks, toggle, range);
            return false;
        };
        let Some(row) = self.arrangement.rows.find(id) else {
            return false;
        };
        let st = self.arrangement.rows.tracks[row].state;
        let p = &mut self.session.project;
        match slot {
            Slot::Monitor => p.set_track_monitoring(id, !st.monitoring),
            Slot::Arm => p.set_track_armed(id, !st.armed),
            // Not while an envelope reads the mute: the pip shows the envelope's answer.
            Slot::Mute if p.is_automation_reading_now(id, key::MUTED) => return false,
            Slot::Mute => p.set_track_muted(id, !st.muted),
            Slot::Solo if exclusive => p.set_track_solo_exclusive(id),
            Slot::Solo => p.set_track_soloed(id, !st.soloed),
            Slot::Phase => p.set_track_phase_invert(id, !st.phase),
            Slot::PanValue | Slot::GainValue => {
                self.header_value = Some(super::header_values::ValuePress {
                    track: id,
                    value: slot,
                    at: (x, y),
                });
                return false;
            }
            Slot::Fx => {
                // The power half switches the chain; the FX half opens its panel (with the devices).
                if x >= (rect.x + rect.w / 2) as f32 {
                    // Heard and shown already.
                    self.set_chain_bypass(ui, id, !st.fx_bypassed);
                    return false;
                }
                self.request_track_fx(id, rect);
            }
            Slot::Fader if clicks >= 2 => p.set_track_gain(id, 1.0),
            Slot::Pan if clicks >= 2 => p.set_track_pan(id, 0.0),
            Slot::Fader | Slot::Pan => {
                let (gesture, value) = if slot == Slot::Fader {
                    (
                        ParamGesture::new(0.0, f64::from(fader_top_gain()), 1.0),
                        fader_value(rect, x),
                    )
                } else {
                    (ParamGesture::new(-1.0, 1.0, 0.0), st.pan)
                };
                let mut drag = HeaderDrag {
                    id,
                    slot,
                    rect,
                    start_y: y,
                    start: if slot == Slot::Fader { value } else { st.pan },
                    gesture,
                };
                let mut steps = drag.gesture.grab();
                // A press on the fader jumps it to where it was pressed.
                steps.extend(drag.gesture.changed(f64::from(value)));
                self.header_drag = Some(drag);
                self.apply_steps(id, slot, steps);
                return false;
            }
            _ => return false,
        }
        true
    }

    /// The pointer moved with a control held, or let go of it: the value follows (the fader to x,
    /// the pan 120 px a sweep upwards), and the release commits it as one undo step.
    fn header_move(&mut self, x: f32, y: f32, released: bool) {
        let Some(mut d) = self.header_drag.take() else {
            return;
        };
        let value = match d.slot {
            Slot::Fader => fader_value(d.rect, x),
            _ => dragged_pan(d.start, d.start_y - y, 120.0),
        };
        let steps = if released {
            d.gesture.release(f64::from(value))
        } else {
            d.gesture.changed(f64::from(value))
        };
        let (id, slot) = (d.id, d.slot);
        if !released {
            self.header_drag = Some(d);
        }
        self.apply_steps(id, slot, steps);
    }

    /// A gesture's steps carried out: the live value onto the engine and the header, the commit
    /// into the project.
    pub(super) fn apply_steps(&mut self, id: Uuid, slot: Slot, steps: Vec<GestureStep>) {
        for step in steps {
            match step {
                // A write pass opens on the grab and a Touch pass closes before the commit.
                GestureStep::Touch(held) => self.automation_touch(id, slot, held),
                GestureStep::Live(v) => {
                    if let Some(p) = self.audio.handle.track_params(id) {
                        if slot == Slot::Fader {
                            p.set_gain(v);
                        } else {
                            p.set_pan(v);
                        }
                    }
                    self.automation_sample(id, slot, v);
                    self.arrangement.held = Some((id, slot, v));
                }
                GestureStep::Commit(v) => {
                    self.arrangement.held = None;
                    // Not while an envelope reads the control: the hand grabbed it where the
                    // envelope had put it, and committing that would overwrite the manual value
                    // underneath. The engine takes the box's value back.
                    let k = if slot == Slot::Fader {
                        key::GAIN
                    } else {
                        key::PAN
                    };
                    if self.session.project.is_automation_reading_now(id, k) {
                        self.audio.handle.apply_live_params(&self.session.project);
                        continue;
                    }
                    if slot == Slot::Fader {
                        self.session.project.set_track_gain(id, v);
                    } else {
                        self.session.project.set_track_pan(id, v);
                    }
                }
            }
        }
    }

    /// A press on a header's body (C++ `mouseDown`): the folder's disclosure cycles its fold;
    /// otherwise the track is selected -- ⌘ adds or removes it, ⇧ selects the run of tracks up to
    /// it -- and a plain press on a movable track may become a drag to another place.
    fn body_press(&mut self, x: f32, y: f32, clicks: u8, toggle: bool, range: bool) {
        if let Some(id) = self.arrangement.on_disclosure(x, y) {
            let r = self
                .arrangement
                .rows
                .find(id)
                .map(|i| self.arrangement.rows.tracks[i].collapse);
            self.session
                .project
                .set_track_collapse(id, (r.unwrap_or(0) + 1) % 3);
            return;
        }
        let Some(lane) = self.arrangement.lane_at(y).copied() else {
            return;
        };
        let rows = &self.arrangement.rows;
        let t = &rows.tracks[lane.index];
        let id = t.id;
        // A second plain click on the name of the selected track names it, on the release.
        let on_name = self
            .arrangement
            .slot_at(x, y)
            .is_some_and(|(sid, s, _)| sid == id && s == Slot::Name);
        // A double click on the name or the bare body names it too (C++ `mouseDoubleClick`): the
        // controls have their own, and the fold triangle returned above.
        let twice = clicks >= 2 && t.caps.can_be_renamed();
        self.header_name =
            (!toggle && !range && (twice || (on_name && self.view.is_sole_selected_track(id))))
                .then_some(id);
        self.view.clear_clip_selection();
        self.view.clear_comp_selection();
        if toggle {
            self.view.toggle_track_selection(id);
        } else if range {
            let order: Vec<_> = rows.tracks.iter().map(|t| t.id).collect();
            let range: Vec<_> = self
                .view
                .range_to_track(&order, id)
                .into_iter()
                .filter(|r| {
                    *r == id
                        || rows
                            .find(*r)
                            .is_some_and(|i| rows.tracks[i].caps.can_be_reordered())
                })
                .collect();
            self.view.set_selected_tracks(range, Some(id));
        } else {
            self.view.select_track(Some(id));
            if t.caps.can_be_reordered() {
                self.header_body = Some((id, y));
            }
        }
    }

    /// A body press moved more than 5 px: where the track would land, shown as a line.
    fn reorder_drag(&mut self, x: f32, y: f32) {
        let Some((id, from)) = self.header_body else {
            return;
        };
        if self.arrangement.drop.is_none() && (y - from).abs() <= 5.0 {
            return;
        }
        let a = &self.arrangement;
        let cy = (a.scroll_y + f64::from(y)).round() as i32;
        let height = (a.height as i32 - 1).max(0);
        let cy = cy.clamp(0, (a.scroll_y as i32) + height);
        let (slot, depth) =
            track_drop::drop_slot_and_depth(&a.rows, a.lanes(), f64::from(x), cy, id);
        self.arrangement.drop = Some((slot, depth));
        // A press that became a drag names nothing.
        self.header_name = None;
    }

    /// The release of a body press: the move, if it was dragged. True when the project changed.
    fn reorder_drop(&mut self) -> bool {
        let pressed = self.header_body.take();
        let (Some((id, _)), Some((slot, depth))) = (pressed, self.arrangement.drop.take()) else {
            return false;
        };
        let a = &self.arrangement;
        let parent = track_drop::parent_for_drop(&a.rows, a.lanes(), slot, depth, id);
        let (rows, lanes) = (a.rows.clone(), a.lanes().to_vec());
        let before = self.session.project.graph().history_mark();
        track_drop::drop_track_at(&mut self.session.project, &rows, &lanes, id, slot, parent);
        self.session.project.graph().history_mark() != before
    }
}

/// A header fader or pan knob being dragged.
pub struct HeaderDrag {
    id: Uuid,
    slot: Slot,
    rect: SlotRect,
    start_y: f32,
    start: f32,
    gesture: ParamGesture,
}

/// The gain at x on a header fader, read back the way `zonus_ui::paint_slider` drew it: the
/// thumb's centre under the pointer (C++ `faderRange().convertFrom0to1`).
pub(crate) fn fader_value(rect: SlotRect, x: f32) -> f32 {
    let r = zonus_ui::Rect::new(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let at = zonus_ui::Point::new(x, r.y + r.h / 2.0);
    fader_range().convert_from_0to1(zonus_ui::slider_proportion_at(
        r,
        zonus_ui::Axis::Horizontal,
        at,
    ))
}
