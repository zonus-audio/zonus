//! The cue mix in the app (C++ `MixerViewCue.cpp` and the cue branches of `MixerView`'s gestures and
//! menus): while a bus is the mixer's master, a strip's fader and pan are its send's, heard live
//! while held and written once on the release (`cue_mix`), M and Ø the send's, OUT the send's tap;
//! the master column's M and S are the bus's. The menus enter, leave and convert the mix.

use zonus_app_core::cue_mix::{self as cm, CueOutcome};
use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::mixer::MixerSlot;
use zonus_app_core::strip_math::{dragged_pan, fader_top_gain, parse_db_to_gain, parse_pan_label};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::mixer::{MixerPress, fader_gain_at};
use super::mixer_sends::MixerMenuFor;

/// A strip's fader or pan held in a cue mix: its send's level or pan, from the press.
#[derive(Clone, Copy, Debug)]
pub struct CueDrag {
    pub track: Uuid,
    pub pan: bool,
    fader: IRect,
    start_y: f32,
    start: f32,
    pub value: f32,
    moved: bool,
}

impl ZonusApp {
    /// A press a cue mix answers instead of the track: `Some(())` when it took it.
    pub(crate) fn mixer_cue_press(
        &mut self,
        ui: &mut Ui,
        (id, slot, rect): (Uuid, MixerSlot, IRect),
        y: f32,
        clicks: u8,
        solo_exclusive: bool,
    ) -> Option<()> {
        let bus = self.mixer.cue_bus()?;
        let cue = self.mixer.cue;
        let p = &mut self.session.project;
        let edited = if id == bus {
            // The master column is the bus: its M and S stand where MONO and DIM do.
            let st = self.mixer.master.as_ref().map(|m| m.state)?;
            match slot {
                MixerSlot::Mono => p.set_track_muted(bus, !st.muted),
                MixerSlot::Dim if solo_exclusive => p.set_track_solo_exclusive(bus),
                MixerSlot::Dim => p.set_track_soloed(bus, !st.soloed),
                _ => return None,
            }
            self.after_track_edit(ui);
            return Some(());
        } else {
            let cs = self.mixer.cue_send(id);
            match slot {
                MixerSlot::Fader if clicks >= 2 => cue.commit_gain(p, id, 1.0),
                MixerSlot::Pan if clicks >= 2 => cue.commit_pan(p, id, 0.0),
                MixerSlot::Fader | MixerSlot::Pan => {
                    let pan = slot == MixerSlot::Pan;
                    // A press on the fader jumps it to where it was pressed, as a track's does.
                    let value = if pan {
                        cs.map_or(0.0, |c| c.pan)
                    } else {
                        fader_gain_at(rect, y).clamp(0.0, fader_top_gain())
                    };
                    let d = CueDrag {
                        track: id,
                        pan,
                        fader: rect,
                        start_y: y,
                        start: value,
                        value,
                        moved: !pan,
                    };
                    self.hear_cue(&d);
                    self.mixer_press = Some(MixerPress::CueLevel(d));
                    self.show_mixer(ui);
                    return Some(());
                }
                MixerSlot::Mute => cue.set_muted(p, id, !cs.is_some_and(|c| c.mute)),
                MixerSlot::Phase => cue.set_phase(p, id, !cs.is_some_and(|c| c.phase)),
                // OUT is the send's tap: a track not in the mix has none to set.
                MixerSlot::OutPad => {
                    if let Some(rows) = cue.tap_menu(p, id) {
                        self.show_mixer_menu_for(ui, &rows, rect, MixerMenuFor::CueTap(id));
                    }
                    return Some(());
                }
                _ => return None,
            }
        };
        if edited {
            self.after_send_edit(ui);
        }
        Some(())
    }

    /// The send heard at the held value, when there is a send to hear; a track joining the mix is
    /// heard from the release, which makes its send.
    fn hear_cue(&self, d: &CueDrag) {
        let Some(cs) = self.mixer.cue_send(d.track) else {
            return;
        };
        let (h, i) = (&self.audio.handle, cs.index as usize);
        if d.pan {
            h.set_send_pan_live(d.track, i, d.value);
        } else {
            h.set_send_gain_live(d.track, i, d.value);
        }
    }

    /// The held cue fader or pan follows the pointer, and the release writes it once.
    pub(crate) fn mixer_cue_drag(&mut self, ui: &mut Ui, mut d: CueDrag, y: f32, released: bool) {
        if !released {
            d.moved = true;
            d.value = if d.pan {
                dragged_pan(d.start, d.start_y - y, 120.0)
            } else {
                fader_gain_at(d.fader, y).clamp(0.0, fader_top_gain())
            };
            self.hear_cue(&d);
            self.mixer_press = Some(MixerPress::CueLevel(d));
            self.show_mixer(ui);
            return;
        }
        let cue = self.mixer.cue;
        let p = &mut self.session.project;
        let edited = d.moved
            && if d.pan {
                cue.commit_pan(p, d.track, d.value)
            } else {
                cue.commit_gain(p, d.track, d.value)
            };
        if edited {
            self.after_send_edit(ui);
        } else {
            self.show_mixer(ui);
        }
    }

    /// A held cue control, for the strips to show it before the release.
    pub(crate) fn mixer_cue_held(&self) -> Option<(Uuid, MixerSlot, f32)> {
        match &self.mixer_press {
            Some(MixerPress::CueLevel(d)) => Some((
                d.track,
                if d.pan {
                    MixerSlot::Pan
                } else {
                    MixerSlot::Fader
                },
                d.value,
            )),
            _ => None,
        }
    }

    /// The cue items for a strip's menu, and the mixer menu's cue section.
    pub(crate) fn mixer_cue_strip_items(&self, track: Uuid) -> Vec<MenuRow> {
        self.mixer.cue.strip_items(&self.session.project, track)
    }

    pub(crate) fn mixer_cue_section(&self) -> Vec<MenuRow> {
        self.mixer.cue.section(&self.session.project)
    }

    /// A send position's "Mix into <target>", when its target can be a cue bus.
    pub(crate) fn mixer_cue_send_items(&self, target: Uuid) -> Vec<MenuRow> {
        let p = &self.session.project;
        let fit = p.track_box(target).is_some()
            && !p.caps(target).is_some_and(|c| c.is_master() || c.is_vca())
            && self.mixer.cue_bus() != Some(target);
        if !fit {
            return Vec::new();
        }
        vec![
            MenuRow::Separator,
            zonus_app_core::menu_rows::item(cm::MIX_INTO, &cm::mix_into_label(p, target)),
        ]
    }

    /// A cue item chosen from a menu opened on `track` (the strip, the send's target or the tap's
    /// strip). False when `id` is not one.
    pub(crate) fn mixer_cue_choice(&mut self, ui: &mut Ui, track: Option<Uuid>, id: u32) -> bool {
        if !cm::is_cue_item(id) {
            return false;
        }
        match self.mixer.cue.perform(&mut self.session.project, track, id) {
            CueOutcome::Project => self.after_send_edit(ui),
            CueOutcome::View => self.refresh_mixer(ui),
            CueOutcome::Nothing => {}
        }
        true
    }

    /// The read-out's text in a cue mix: the send's level or pan, the control above it.
    pub(crate) fn mixer_cue_readout(&self, id: Uuid, slot: MixerSlot) -> Option<String> {
        self.mixer.cue_bus().filter(|b| *b != id)?;
        let cs = self.mixer.cue_send(id);
        Some(if slot == MixerSlot::GainReadout {
            zonus_app_core::strip_math::gain_db_label(cs.map_or(0.0, |c| c.gain))
        } else {
            zonus_app_core::strip_math::pan_label(cs.map_or(0.0, |c| c.pan))
        })
    }

    /// A read-out typed in a cue mix: the send's. `None` outside one (the track's then).
    pub(crate) fn mixer_cue_typed(
        &mut self,
        ui: &mut Ui,
        id: Uuid,
        slot: MixerSlot,
        text: &str,
    ) -> Option<()> {
        self.mixer.cue_bus().filter(|b| *b != id)?;
        let cue = self.mixer.cue;
        let p = &mut self.session.project;
        let edited = if slot == MixerSlot::GainReadout {
            parse_db_to_gain(text)
                .is_some_and(|g| cue.commit_gain(p, id, g.clamp(0.0, fader_top_gain())))
        } else {
            parse_pan_label(text).is_some_and(|v| cue.commit_pan(p, id, v.clamp(-1.0, 1.0)))
        };
        if edited {
            self.after_send_edit(ui);
        }
        Some(())
    }
}
