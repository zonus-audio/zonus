//! The S/R pad in the app (C++ `trackio::showSendList` and `sendcable::CableDrag`): a press on a
//! half arms a send cable; dragged, the cable goes to the header it is dropped on (`send_cable`),
//! and a press that never moved opens that half's list under it -- sends on the left, receives on
//! the right. What the list reports is `send_list`'s to carry out; after an edit the engine takes
//! the sends again and the list is read again from the document.

use zonus_app_core::channel_routes::SendRef;
use zonus_app_core::route_menu::Route;
use zonus_app_core::send_cable::{CableDrag, Source};
use zonus_app_core::send_list::{ChannelChoice, ListKind, Press, SendList};
use zonus_app_core::track_slots::Rect as IRect;
use zonus_app_core::track_slots::Slot;
use zonus_app_ui::send_list::SendListEvent;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// A press on `track`'s S/R pad `pad` at (x, y): the cable of that half, armed. When the
    /// track is part of a selection of more than one, the cable is the selection's.
    pub(crate) fn arm_cable(&mut self, track: Uuid, pad: IRect, x: f32, y: f32) {
        let receive = x >= (pad.x + pad.w / 2) as f32;
        let source = Source::pulled_from(track, receive, self.view.selected_tracks());
        self.arrangement.cable = Some(CableDrag::arm(&self.session.project, source, x, y));
    }

    /// The pointer moved with a cable armed: it follows, over the header or the mixer strip under
    /// it. False when no cable is armed.
    pub(crate) fn cable_drag(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        self.cable_follow(ui, super::cables::CableView::Headers, x, y)
    }

    /// The press let go with a cable armed: dropped on the header or the strip under it (⌥:
    /// pre-fader), or, when it never moved, the click that opens the half's list. False when no
    /// cable is armed.
    pub(crate) fn cable_release(&mut self, ui: &mut Ui, x: f32, y: f32, alt: bool) -> bool {
        match self.cable_drop(ui, super::cables::CableView::Headers, x, y, alt) {
            None => false,
            Some(true) => true,
            Some(false) => {
                let Some(c) = self.arrangement.cable.take() else {
                    return true;
                };
                if let Some((track, Slot::SendsReceives, pad)) =
                    self.arrangement.slot_at(c.from.0, c.from.1)
                {
                    self.open_send_list(ui, track, pad, c.from.0);
                }
                true
            }
        }
    }

    /// The list of the S/R half under `x` on `track`'s pad `pad`, opened under that half.
    pub(crate) fn open_send_list(&mut self, ui: &mut Ui, track: Uuid, pad: IRect, x: f32) {
        let (left, w, half) = (pad.x as f32, pad.w as f32, (pad.w / 2) as f32);
        let (kind, ax, aw) = if x < left + half {
            (ListKind::Sends, left, half)
        } else {
            (ListKind::Receives, left + half, w - half)
        };
        let list = SendList::of(&self.session.project, track, kind);
        let anchor = zonus_ui::Rect::new(ax, pad.y as f32, aw, pad.h as f32);
        let popup = self
            .main_arrangement()
            .and_then(|panel| panel.open_send_list(ui, list.clone(), anchor));
        self.send_list = popup.map(|id| (id, list));
    }

    /// What the open list reported.
    pub(crate) fn send_list_event(&mut self, ui: &mut Ui, e: SendListEvent) {
        let Some((popup, mut list)) = self.send_list.take() else {
            return;
        };
        let outcome = self.apply_list_event(&mut list, e);
        if let ListOutcome::Edited = outcome {
            self.after_list_edit(ui, &mut list);
        }
        // The list first: a menu stands under the cell its list says opened it.
        if let Some(panel) = self.main_arrangement() {
            panel.set_send_list(ui, popup, list.clone());
        }
        self.send_list = Some((popup, list));
        match outcome {
            ListOutcome::Menu(rows) => {
                if let Some(panel) = self.main_arrangement() {
                    panel.show_send_list_menu(ui, popup, &rows);
                }
            }
            ListOutcome::Range(r, route) => {
                self.ask_range(ui, super::matrix::RangeFor::Send(r, route), None)
            }
            ListOutcome::Edited | ListOutcome::Nothing => {}
        }
    }

    /// The S/R popup's list read again from the document, when one is open.
    pub(crate) fn refresh_open_send_list(&mut self, ui: &mut Ui) {
        let Some((popup, list)) = self.send_list.take() else {
            return;
        };
        let list = SendList::of(&self.session.project, list.track, list.kind);
        if let Some(panel) = self.main_arrangement() {
            panel.set_send_list(ui, popup, list.clone());
        }
        self.send_list = Some((popup, list));
    }

    /// The engine takes the sends again, the list is read again, every view follows.
    pub(crate) fn after_list_edit(&mut self, ui: &mut Ui, list: &mut SendList) {
        // The sends are built into the engine's tracks.
        if let Err(e) = self.adopt_engine() {
            eprintln!("zonus: {e}");
        }
        *list = SendList::of(&self.session.project, list.track, list.kind);
        self.refresh_arrangement(ui);
    }

    /// What a list (the S/R popup's, or one of the Routing panel's) reported, carried out on it: a
    /// held knob heard through the engine's live sends, the release written once, the add menu.
    pub(crate) fn apply_list_event(
        &mut self,
        list: &mut SendList,
        e: SendListEvent,
    ) -> ListOutcome {
        let hw = list.kind == ListKind::Hardware;
        let resets = matches!(e, SendListEvent::Press { mods, .. }
            if self.held(mods).is(zonus_app_core::keymap_defaults::role::VALUE_RESET));
        let busses: Vec<String> = self
            .audio_settings
            .output_busses
            .iter()
            .map(|b| b.name.clone())
            .collect();
        let p = &mut self.session.project;
        let h = &self.audio.handle;
        let hear = |track, index, pan: bool, v| match (hw, pan) {
            (true, true) => h.set_hw_send_pan_live(track, index, v),
            (true, false) => h.set_hw_send_gain_live(track, index, v),
            (false, true) => h.set_send_pan_live(track, index, v),
            (false, false) => h.set_send_gain_live(track, index, v),
        };
        let edited = match e {
            SendListEvent::Press { x, y, clicks, .. } => {
                // `value.reset` held, or a knob's second click: back to its default.
                let reset = resets || clicks >= 2;
                match list.press(p, x as i32, y as i32, reset) {
                    Press::Edited => true,
                    Press::Add => {
                        return ListOutcome::Menu(if hw {
                            list.add_output_menu(p, &busses)
                        } else {
                            list.add_menu(p)
                        });
                    }
                    Press::Channels(i) => return ListOutcome::Menu(list.channel_menu(i)),
                    Press::Drag | Press::Nothing => false,
                }
            }
            SendListEvent::Drag { y } => {
                list.drag_to(y as i32);
                // Heard while held; the box is written on the release.
                if let Some((track, index, pan, v)) = list.live() {
                    hear(track, index, pan, v);
                }
                false
            }
            SendListEvent::Release => {
                let held = list.live();
                let committed = list.release(p);
                // Not committed (an envelope reads it): the engine goes back to the box's value.
                if let (false, Some((track, index, pan, _))) = (committed, held) {
                    let back = if hw {
                        p.hw_sends(track).get(index).map(|s| (s.gain, s.pan))
                    } else {
                        p.sends(track).get(index).map(|s| (s.gain, s.pan))
                    };
                    if let Some((g, pn)) = back {
                        hear(track, index, pan, if pan { pn } else { g });
                    }
                }
                committed
            }
            SendListEvent::Resized(_) => false,
            SendListEvent::Menu(id) if SendList::is_channel_item(id) => {
                match list.channel_choice(p, id) {
                    ChannelChoice::Edited => true,
                    ChannelChoice::TypeRange => match list.menu_channels() {
                        Some(c) => return ListOutcome::Range(c.send, c.route.clone()),
                        None => false,
                    },
                    ChannelChoice::Nothing => false,
                }
            }
            SendListEvent::Menu(id) if hw => list.add_output(p, id, &busses),
            SendListEvent::Menu(id) => list.add(p, id),
        };
        if edited {
            ListOutcome::Edited
        } else {
            ListOutcome::Nothing
        }
    }
}

/// What a list's event came to.
pub(crate) enum ListOutcome {
    Edited,
    /// The add button's or a channel cell's menu opens.
    Menu(Vec<zonus_app_core::menu_rows::MenuRow>),
    /// "Range…" in a channel cell's menu: the range is asked for.
    Range(SendRef, Route),
    Nothing,
}
