//! A track a solo silences stays silent, its FX tails included, playing and stopped, rendered ahead
//! or in the callback. What passes a soloed track's
//! sound on (a folder, a send's target) still sounds, and so does a note played by hand.

use zonus_engine::track::{Send, Track};
use zonus_plugin_api::{EventKind, PluginProcessor, ProcessIo, ProcessStatus};

use crate::anticipation::{BLOCK, Rig, device, id, master, ramp, rig};

/// How long [`Echo`] holds what it is given.
const DELAY: usize = 6 * BLOCK;
const LEN: usize = 200 * BLOCK;

/// Its input, `DELAY` samples late and nothing else.
struct Echo {
    line: Vec<[f32; 2]>,
    at: usize,
}
impl Echo {
    fn boxed() -> Box<dyn PluginProcessor> {
        Box::new(Self {
            line: vec![[0.0; 2]; DELAY],
            at: 0,
        })
    }
}
impl PluginProcessor for Echo {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for i in 0..io.frames {
            for ch in 0..2 {
                let held = self.line[self.at][ch];
                self.line[self.at][ch] = io.inputs[0].channels[ch][i];
                io.outputs[0].channels[ch][i] = held;
            }
            self.at = (self.at + 1) % DELAY;
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {
        self.line.fill([0.0; 2]);
    }
}

/// A constant while a note is held, ringing for `DELAY` samples after its release.
#[derive(Default)]
struct Synth {
    held: bool,
    release: usize,
}
impl PluginProcessor for Synth {
    fn process(&mut self, io: &mut ProcessIo<'_>) -> ProcessStatus {
        for e in io.events_in.as_slice() {
            // An audition's notes arrive as the MIDI bytes it queued.
            let EventKind::Midi { bytes, .. } = e.kind else {
                continue;
            };
            match bytes[0] & 0xf0 {
                0x90 => self.held = true,
                0x80 if self.held => (self.held, self.release) = (false, DELAY),
                _ => {}
            }
        }
        for i in 0..io.frames {
            let on = self.held || self.release > 0;
            self.release = self.release.saturating_sub(1);
            for ch in 0..2 {
                io.outputs[0].channels[ch][i] = if on { 0.5 } else { 0.0 };
            }
        }
        ProcessStatus::Continue
    }
    fn reset(&mut self) {}
}

fn echo(n: i32) -> Track {
    let mut t = ramp(n, LEN);
    t.add_effect(device(Echo::boxed()), id(900 + n as u128));
    t
}

/// A track of no clips: a folder, a return.
fn bare(n: i32, name: &str, processor: Box<dyn PluginProcessor>) -> Track {
    let mut t = Track::new(n, name);
    t.set_box_id(id(n as u128));
    t.add_effect(device(processor), id(900 + n as u128));
    t
}

/// A soloed track with its fader closed, so all that is heard is the rest.
fn unheard_solo(n: i32) -> Track {
    let t = ramp(n, LEN);
    t.params().set_soloed(true);
    t.params().set_gain(0.0);
    t
}

/// The loudest sample of the next `blocks`.
fn peak(r: &Rig, blocks: usize) -> f32 {
    r.outs();
    r.pump(blocks);
    let [left, right] = r.outs();
    left.iter().chain(&right).fold(0.0, |m, v| m.max(v.abs()))
}

/// Stopped, and past the output de-clicker's 4 ms ramp.
fn stop(r: &Rig) {
    r.handle.transport().stop();
    r.pump(2);
}

#[test]
fn a_stop_under_a_solo_does_not_let_out_a_silenced_tracks_tail() {
    // The person's report (2026-12-14): rendered ahead, the silenced track's delay kept filling,
    // and the stop brought the track back to the callback, which played it out.
    for lookahead in [0, 100] {
        let r = rig(vec![master(), echo(1), unheard_solo(2)], lookahead);
        r.handle.transport().play();
        assert_eq!(peak(&r, 20), 0.0, "playing, {lookahead} ms ahead");
        assert_eq!(r.is_ahead(1), lookahead > 0);
        r.handle.transport().stop();
        assert_eq!(peak(&r, 10), 0.0, "stopped, {lookahead} ms ahead");
    }
}

#[test]
fn a_solo_cuts_a_ringing_tail_at_once_and_without_one_it_rings() {
    for lookahead in [0, 100] {
        for solo in [false, true] {
            let r = rig(vec![master(), echo(1), ramp(2, LEN)], lookahead);
            r.handle.track_params(id(2)).unwrap().set_gain(0.0);
            r.handle.transport().play();
            r.pump(20);
            r.handle.track_params(id(2)).unwrap().set_soloed(solo);
            r.pump(2);
            let playing = peak(&r, 2);
            stop(&r);
            let stopped = peak(&r, 2);
            assert_eq!(playing > 0.1, !solo, "{playing}, {lookahead} ms ahead");
            assert_eq!(stopped > 0.1, !solo, "{stopped}, {lookahead} ms ahead");
        }
    }
}

#[test]
fn a_device_window_opened_under_a_solo_does_not_let_the_tail_out() {
    let r = rig(vec![master(), echo(1), unheard_solo(2)], 100);
    r.handle.transport().play();
    r.pump(20);
    r.handle.track_params(id(1)).unwrap().set_editor_open(true);
    assert_eq!(peak(&r, 10), 0.0);
    assert!(!r.is_ahead(1), "the open window took it back");
}

#[test]
fn a_soloed_tracks_folder_and_return_keep_their_tails() {
    // Heard only through the folder's echo, or only through the return's.
    let mut child = ramp(1, LEN);
    child.set_parent_box_id(id(3));
    child.params().set_soloed(true);
    let mut folder = bare(3, "Folder", Echo::boxed());
    folder.set_folder(true);
    let in_folder = vec![master(), child, folder];

    let mut source = ramp(1, LEN);
    source.params().set_soloed(true);
    source.params().set_master_send(false);
    source.set_sends(vec![Send {
        target: id(3),
        ..Send::default()
    }]);
    let sent = vec![master(), source, bare(3, "Return", Echo::boxed())];

    for (what, tracks) in [("folder", in_folder), ("return", sent)] {
        let r = rig(tracks, 100);
        r.handle.transport().play();
        r.pump(20);
        let playing = peak(&r, 2);
        assert!(playing > 0.1, "{what}, playing: {playing}");
        stop(&r);
        let stopped = peak(&r, 2);
        assert!(stopped > 0.1, "{what}, stopped: {stopped}");
    }
}

#[test]
fn a_note_auditioned_on_a_silenced_track_sounds_and_rings_out() {
    let mut synth = Track::new(1, "Synth");
    synth.set_box_id(id(1));
    let mut d = device(Box::<Synth>::default());
    d.info.note_ports.inputs = 1;
    synth.add_effect(d, id(901));
    let r = rig(vec![master(), synth, unheard_solo(2)], 100);
    r.pump(2);
    let p = r.handle.track_params(id(1)).unwrap();
    p.preview_note_on(60, 100, 1);
    let held = peak(&r, 2);
    assert!(held > 0.1, "held: {held}");
    p.preview_note_off();
    r.pump(1);
    let released = peak(&r, 2);
    assert!(released > 0.1, "its release: {released}");
}

#[test]
fn an_earlier_audition_does_not_open_the_track_for_the_next_stop() {
    let r = rig(vec![master(), echo(1), unheard_solo(2)], 100);
    let p = r.handle.track_params(id(1)).unwrap();
    p.preview_note_on(60, 100, 1);
    r.pump(1);
    p.preview_note_off();
    r.pump(2);
    r.handle.transport().play();
    r.pump(20);
    assert!(r.is_ahead(1));
    r.handle.transport().stop();
    assert_eq!(peak(&r, 10), 0.0);
}
