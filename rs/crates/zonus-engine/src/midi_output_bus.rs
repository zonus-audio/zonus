//! The MIDI output side (the C++ `engine/MidiOutputBus`): the open ports and the one thread that
//! writes to them.
//!
//! The audio thread never touches a port. It pushes timestamped three-byte events into a lock-free
//! single-producer ring (`MidiOutSender`, `rtrb`), and a sender thread hands them to the ports
//! through `zonus-io-api`, whose backends deliver at the timestamp (or as soon as it has come).
//! Only channel voice messages go out; clock, active sensing and SysEx are dropped at the door.
//!
//! Two things C++ did from the message thread into the audio thread's ring (a second producer on a
//! single-producer ring) are the sender thread's here: dropping what is queued, and panic.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use zonus_io_api::{MidiBackend, MidiDirection, MidiOutput};
use zonus_plugin_api::{EventKind, EventList};

/// No port: what a destination naming nothing, or a device this machine lacks, resolves to.
pub const NO_PORT: i32 = -1;
/// Room for a dense block and a long backlog. Overflow drops the NEWEST: the oldest is the note-on
/// whose off is still coming.
pub const RING_CAPACITY: usize = 8192;
/// How long the sender sleeps with nothing to do.
const IDLE_WAIT: Duration = Duration::from_millis(2);

/// The two rules a message crossing to a port obeys.
pub mod midiout {
    /// A channel voice message: notes, controllers, bend, pressure, aftertouch, program change.
    pub fn is_sendable(status: u8) -> bool {
        (0x80..=0xef).contains(&status)
    }

    /// 0 leaves the message on its channel; 1..16 rewrites it.
    pub fn force_channel(status: u8, channel: i32) -> u8 {
        if !(1..=16).contains(&channel) {
            return status;
        }
        (status & 0xf0) | ((channel - 1) as u8 & 0x0f)
    }

    /// How many bytes a channel voice message of this status has.
    pub fn length(status: u8) -> usize {
        match status & 0xf0 {
            0xc0 | 0xd0 => 2,
            _ => 3,
        }
    }
}

/// A plugin-API event as MIDI bytes, when it is one.
pub fn event_bytes(kind: &EventKind) -> Option<[u8; 3]> {
    let vel = |v: f32| (v * 127.0).round().clamp(0.0, 127.0) as u8;
    match *kind {
        EventKind::NoteOn {
            channel,
            key,
            velocity,
            ..
        } => Some([0x90 | (channel & 0x0f), key & 0x7f, vel(velocity)]),
        EventKind::NoteOff {
            channel,
            key,
            velocity,
            ..
        } => Some([0x80 | (channel & 0x0f), key & 0x7f, vel(velocity)]),
        EventKind::Midi { bytes, .. } => Some(bytes),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct OutEvent {
    at_ns: u64,
    port: i32,
    bytes: [u8; 3],
    /// The queue generation it was pushed in; a stale one is dropped.
    epoch: u32,
}

struct Port {
    name: String,
    out: Box<dyn MidiOutput>,
}

struct Shared {
    ports: Mutex<Vec<Port>>,
    epoch: AtomicU32,
    panic: AtomicBool,
    stop: AtomicBool,
    overflowed: AtomicBool,
}

/// The audio thread's end: one block of a track's MIDI for a port.
pub struct MidiOutSender {
    tx: rtrb::Producer<OutEvent>,
    shared: Arc<Shared>,
}

impl MidiOutSender {
    fn push(&mut self, e: OutEvent) -> bool {
        if self.tx.push(e).is_err() {
            self.shared.overflowed.store(true, Ordering::Release);
            return false;
        }
        true
    }

    /// AUDIO THREAD. Queue a block for `port`: an event at sample offset `t` leaves at
    /// `block_start_ns + t / sample_rate`. `force_channel` 0 keeps each message's channel, 1..16
    /// rewrites it. False when anything was dropped for want of room.
    pub fn send(
        &mut self,
        port: i32,
        events: &EventList,
        block_start_ns: u64,
        sample_rate: f64,
        force_channel: i32,
    ) -> bool {
        if port < 0 || sample_rate <= 0.0 {
            return true;
        }
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        let ns_per_sample = 1.0e9 / sample_rate;
        let mut all = true;
        for e in events.as_slice() {
            let Some(mut bytes) = event_bytes(&e.kind).filter(|b| midiout::is_sendable(b[0]))
            else {
                continue;
            };
            bytes[0] = midiout::force_channel(bytes[0], force_channel);
            all &= self.push(OutEvent {
                at_ns: block_start_ns + (ns_per_sample * f64::from(e.time)) as u64,
                port,
                bytes,
                epoch,
            });
        }
        all
    }

    /// AUDIO THREAD. Sustain off then All Notes Off on every channel of `port`: the pedal first, or
    /// the instrument ignores the offs; not All Sound Off, so a piano rings out.
    pub fn all_notes_off(&mut self, port: i32, at_ns: u64) {
        if port < 0 {
            return;
        }
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        for ch in 0..16u8 {
            for bytes in [[0xb0 | ch, 64, 0], [0xb0 | ch, 123, 0]] {
                self.push(OutEvent {
                    at_ns,
                    port,
                    bytes,
                    epoch,
                });
            }
        }
    }
}

/// The message thread's end: the ports, and the sender thread.
pub struct MidiOutputBus {
    backend: Arc<dyn MidiBackend>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

fn silence(out: &mut dyn MidiOutput, at: u64) {
    for ch in 0..16u8 {
        let _ = out.send_at(at, &[0xb0 | ch, 64, 0]);
        let _ = out.send_at(at, &[0xb0 | ch, 123, 0]);
    }
}

fn run(shared: Arc<Shared>, backend: Arc<dyn MidiBackend>, mut rx: rtrb::Consumer<OutEvent>) {
    while !shared.stop.load(Ordering::Acquire) {
        if shared.panic.swap(false, Ordering::AcqRel) {
            // Drop what is queued FIRST: a note-on already in flight must not land after the silence.
            while rx.pop().is_ok() {}
            let now = backend.host_time_ns();
            for p in shared
                .ports
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter_mut()
            {
                silence(p.out.as_mut(), now);
            }
            continue;
        }
        if rx.is_empty() {
            std::thread::sleep(IDLE_WAIT);
            continue;
        }
        // The generation is read under the ports' lock, which `open` holds while it bumps it: an
        // event from before a swap can never reach the port that took its index.
        let mut ports = shared.ports.lock().unwrap_or_else(|e| e.into_inner());
        let epoch = shared.epoch.load(Ordering::Acquire);
        while let Ok(e) = rx.pop() {
            if e.epoch != epoch {
                continue; // addressed to ports that may no longer be at that index
            }
            if let Some(p) = usize::try_from(e.port).ok().and_then(|i| ports.get_mut(i)) {
                let _ = p
                    .out
                    .send_at(e.at_ns, &e.bytes[..midiout::length(e.bytes[0])]);
            }
        }
    }
}

impl MidiOutputBus {
    /// The bus and the audio thread's end of its queue.
    pub fn new(backend: Arc<dyn MidiBackend>) -> (Self, MidiOutSender) {
        let (tx, rx) = rtrb::RingBuffer::new(RING_CAPACITY);
        let shared = Arc::new(Shared {
            ports: Mutex::new(Vec::new()),
            epoch: AtomicU32::new(0),
            panic: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            overflowed: AtomicBool::new(false),
        });
        let (s, b) = (Arc::clone(&shared), Arc::clone(&backend));
        let thread = std::thread::Builder::new()
            .name("Zonus MIDI out".into())
            .spawn(move || run(s, b, rx))
            .ok();
        let sender = MidiOutSender {
            tx,
            shared: Arc::clone(&shared),
        };
        (
            Self {
                backend,
                shared,
                thread,
            },
            sender,
        )
    }

    /// Every MIDI output this machine offers, by name.
    pub fn available_ports(&self) -> Vec<String> {
        self.backend
            .ports()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.direction == MidiDirection::Output)
            .map(|p| p.name)
            .collect()
    }

    /// Open the named ports, closing the rest. A port already open is kept rather than reopened (a
    /// synth loses what it was told); an unknown name is skipped, a normal state. What is closed is
    /// silenced first, and what was queued is dropped: its indices may now name another synth.
    pub fn open(&mut self, names: &[String]) {
        let available = self.backend.ports().unwrap_or_default();
        let mut ports = self.shared.ports.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = std::mem::take(&mut *ports);
        for wanted in names {
            if let Some(i) = old.iter().position(|p| &p.name == wanted) {
                ports.push(old.remove(i));
                continue;
            }
            let info = available
                .iter()
                .find(|p| &p.name == wanted && p.direction == MidiDirection::Output);
            if let Some(out) = info.and_then(|i| self.backend.open_output(&i.id).ok()) {
                ports.push(Port {
                    name: wanted.clone(),
                    out,
                });
            }
        }
        self.shared.epoch.fetch_add(1, Ordering::AcqRel); // under the lock, see `run`
        let now = self.backend.host_time_ns();
        for p in &mut old {
            silence(p.out.as_mut(), now);
        }
    }

    pub fn close_all(&mut self) {
        self.open(&[]);
    }

    pub fn num_ports(&self) -> usize {
        self.shared
            .ports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
    pub fn port_name(&self, index: usize) -> Option<String> {
        self.shared
            .ports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(index)
            .map(|p| p.name.clone())
    }
    /// The index of an open port, or `NO_PORT`.
    pub fn index_of(&self, name: &str) -> i32 {
        self.shared
            .ports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .position(|p| p.name == name)
            .map_or(NO_PORT, |i| i as i32)
    }

    /// Every open port silenced, the queue emptied first: stop, panic, closing a device, quitting.
    pub fn panic_all(&self) {
        self.shared.panic.store(true, Ordering::Release);
    }

    /// Whether the ring overflowed since the last ask; clears it.
    pub fn take_overflowed(&self) -> bool {
        self.shared.overflowed.swap(false, Ordering::AcqRel)
    }
}

impl Drop for MidiOutputBus {
    fn drop(&mut self) {
        self.close_all();
        self.shared.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
