//! The message thread's side of MIDI (the C++ `AudioEngineMidi`): the sources by name, the input
//! ports that feed them, the virtual sources the app feeds itself (the on-screen keyboard, the
//! control surface), the output ports, and the routing that turns each track's source and output
//! names into indices.
//!
//! A source keeps its index for the session: re-opening a port keeps the slot a track is routed
//! to, and a port that is not plugged in today is a normal state (the track routed to it hears
//! nothing). Every port's messages pass the control surface's gate first (`control_input.rs`):
//! what a mapping claims goes to the surface, never to a track.

use std::sync::Arc;

use zonus_io_api::{MidiBackend, MidiDirection, MidiInput};

use crate::control_input::ControlInput;
use crate::live_callback::{Command, EngineHandle};
use crate::midi_input::{MAX_MIDI_SOURCES, MidiSourceTx, midi_source};
use crate::midi_output_bus::MidiOutputBus;
use crate::track_params::{ANY_MIDI_SOURCE, NO_MIDI_OUTPUT, NO_MIDI_SOURCE};

/// The name of the on-screen keyboard's source.
pub const VIRTUAL_KEYBOARD: &str = "Virtual Keyboard";
/// The name of the control surface's source.
pub const CONTROL_SURFACE: &str = "Control Surface";

#[derive(Default)]
pub struct MidiState {
    /// Every source ever added, by slot.
    names: Vec<String>,
    /// The open input ports, by name.
    ports: Vec<(String, Box<dyn MidiInput>)>,
    /// The writing ends the app holds itself, by slot.
    virtual_tx: Vec<(usize, MidiSourceTx)>,
    out_bus: Option<MidiOutputBus>,
    control: ControlInput,
}

impl EngineHandle {
    /// The slot of source `name`, or `NO_MIDI_SOURCE`.
    pub fn midi_source_index(&self, name: &str) -> i32 {
        self.midi
            .names
            .iter()
            .position(|n| n == name)
            .map_or(NO_MIDI_SOURCE, |i| i as i32)
    }

    pub fn midi_source_name(&self, index: usize) -> Option<&str> {
        self.midi.names.get(index).map(String::as_str)
    }

    /// Every source by slot: what a track's MIDI input is chosen from.
    pub fn midi_source_names(&self) -> &[String] {
        &self.midi.names
    }

    /// The open output ports by index: what a track's MIDI output is chosen from.
    pub fn midi_output_names(&self) -> Vec<String> {
        let Some(bus) = self.midi.out_bus.as_ref() else {
            return Vec::new();
        };
        (0..bus.num_ports())
            .filter_map(|i| bus.port_name(i))
            .collect()
    }

    /// The slot for `name`, added if new; then a fresh queue in it, the writing end returned.
    fn add_midi_source(&mut self, name: &str) -> Result<(usize, MidiSourceTx), String> {
        let slot = match self.midi.names.iter().position(|n| n == name) {
            Some(i) => i,
            None if self.midi.names.len() < MAX_MIDI_SOURCES => {
                self.midi.names.push(name.to_string());
                self.midi.names.len() - 1
            }
            None => {
                return Err(format!(
                    "Zonus cannot listen to more than {MAX_MIDI_SOURCES} MIDI sources."
                ));
            }
        };
        let (tx, rx) = midi_source();
        self.send(Command::MidiSource(slot, rx))?;
        Ok((slot, tx))
    }

    /// Open the input ports named (and close the rest): each feeds the source of its name. A name
    /// not plugged in today is skipped in silence. The ports that would not open, with why.
    pub fn open_midi_inputs(&mut self, backend: &dyn MidiBackend, names: &[String]) -> Vec<String> {
        // Close what is no longer wanted FIRST, so it has stopped delivering before the routing is
        // told anything changed.
        self.midi.ports.retain(|(n, _)| names.contains(n));
        let available = backend.ports().unwrap_or_default();
        let mut errors = Vec::new();
        for wanted in names {
            if self.midi.ports.iter().any(|(n, _)| n == wanted) {
                continue;
            }
            let Some(port) = available
                .iter()
                .find(|p| p.direction == MidiDirection::Input && &p.name == wanted)
            else {
                continue;
            };
            match self.add_midi_source(wanted) {
                Ok((slot, tx)) => {
                    match backend.open_input(&port.id, Box::new(self.midi.control.gate(slot, tx))) {
                        Ok(input) => self.midi.ports.push((wanted.clone(), input)),
                        Err(e) => errors.push(format!("{wanted}: {e}")),
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        self.resolve_midi_routing();
        errors
    }

    /// The control surface's claims and queue (message thread): publish what the mappings claim
    /// per source slot, drain what arrived.
    pub fn control_input(&mut self) -> &mut ControlInput {
        &mut self.midi.control
    }

    pub fn close_midi_inputs(&mut self) {
        self.midi.ports.clear();
        self.resolve_midi_routing();
    }

    /// A source the app feeds itself, by name (the keyboard, the control surface); its slot.
    pub fn virtual_midi_source(&mut self, name: &str) -> Result<usize, String> {
        if let Some((slot, _)) = self
            .midi
            .virtual_tx
            .iter()
            .find(|(s, _)| self.midi.names.get(*s).is_some_and(|n| n == name))
        {
            return Ok(*slot);
        }
        let (slot, tx) = self.add_midi_source(name)?;
        self.midi.virtual_tx.push((slot, tx));
        // A track routed to it by name before it existed resolves now.
        self.resolve_midi_routing();
        Ok(slot)
    }

    /// A message into virtual source `slot`, played at `host_time_ns` (the backend's clock).
    pub fn inject_midi(&mut self, slot: usize, host_time_ns: u64, bytes: &[u8]) -> bool {
        self.midi
            .virtual_tx
            .iter_mut()
            .find(|(s, _)| *s == slot)
            .is_some_and(|(_, tx)| tx.push(host_time_ns, bytes))
    }

    /// Open the output ports named on `backend`, the bus made (and its queue handed to the audio
    /// thread) the first time.
    /// Every open MIDI output silenced (all notes off), the queue emptied first; nothing when
    /// none is open.
    pub fn panic_midi_outputs(&self) {
        if let Some(bus) = &self.midi.out_bus {
            bus.panic_all();
        }
    }

    /// The names of the output ports open now, in port order; none before any is opened.
    pub fn open_midi_output_names(&self) -> Vec<String> {
        self.midi.out_bus.as_ref().map_or_else(Vec::new, |bus| {
            (0..bus.num_ports())
                .filter_map(|i| bus.port_name(i))
                .collect()
        })
    }

    pub fn open_midi_outputs(
        &mut self,
        backend: Arc<dyn MidiBackend>,
        names: &[String],
    ) -> Result<(), String> {
        if self.midi.out_bus.is_none() {
            let (bus, sender) = MidiOutputBus::new(backend);
            self.send(Command::MidiOut(Box::new(sender)))?;
            self.midi.out_bus = Some(bus);
        }
        if let Some(bus) = self.midi.out_bus.as_mut() {
            bus.open(names);
        }
        self.resolve_midi_routing();
        Ok(())
    }

    /// Every track's source and output names as indices: an empty source is "any", an empty output
    /// "none" (a track sends to hardware because somebody asked it to).
    pub fn resolve_midi_routing(&mut self) {
        for t in &self.tracks {
            let source = if t.midi_source.is_empty() {
                ANY_MIDI_SOURCE
            } else {
                self.midi_source_index(&t.midi_source)
            };
            t.params.set_midi_source_index(source);
            let output = match self.midi.out_bus.as_ref() {
                Some(bus) if !t.midi_output.is_empty() => bus.index_of(&t.midi_output),
                _ => NO_MIDI_OUTPUT,
            };
            t.params.set_midi_output_index(output);
        }
    }
}
