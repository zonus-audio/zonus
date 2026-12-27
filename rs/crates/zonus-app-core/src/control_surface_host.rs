//! The message-thread half of the MIDI control surface (C++ `ControlSurfaceHost`), without the
//! engine, the project or a window: the user's configurations (`midicontrol.json` beside `ui.json`:
//! a controller belongs to a desk, not to a song), which source slots each mapping claims, what an
//! arriving message is -- its monitor line and its action (`control_surface::resolve`) -- the bank,
//! and the pause a fader waits for before its move becomes one undo step (a MIDI fader has no
//! mouse-up). The app publishes the claims, drains the engine's queue into `receive`, and carries
//! the actions out (`gui_control_surface.rs`).

use std::path::Path;
use std::time::{Duration, Instant};

use zonus_box::Uuid;
use zonus_box::json;
use zonus_model::control_surface::{
    Action, Address, Library, Map, MappingState, Target, TargetKind, address_of, claim_key,
    library_from_json, library_from_value, library_to_json, map_to_value, raw_value, resolve,
};

/// The library's file in the settings folder.
pub const MAP_FILE: &str = "midicontrol.json";

/// How long a control sits still before its move becomes one undo step: a sweep is one edit, and
/// letting go then pressing ⌘Z means what one expects.
pub const COMMIT_DELAY: Duration = Duration::from_millis(350);

/// What a fader moves: a track, or the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackRef {
    Track(Uuid),
    Master,
}

/// A move whose pause is over: write it to the project, as one undo step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Commit {
    pub track: TrackRef,
    pub kind: TargetKind,
    pub value: f32,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    commit: Commit,
    last_move: Instant,
}

/// What arrived, named: the monitor's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitored {
    pub device: String,
    pub address: Address,
    pub raw: i32,
}

/// What a message came to: its monitor line (None for one that is no control), and the action of
/// the mapping bound to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Received {
    pub monitored: Option<Monitored>,
    pub action: Option<Action>,
}

/// A MIDI input for the device chooser: whether the machine offers it, and whether the app has it
/// open (an input switched off in Audio Settings receives nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceOption {
    pub name: String,
    pub present: bool,
    pub open: bool,
}

/// A device as the chooser names it, saying on the item why it cannot be driven.
pub fn device_item_text(o: &DeviceOption) -> String {
    if !o.present {
        format!("{}   (not connected)", o.name)
    } else if !o.open {
        format!("{}   (switched off in Audio Settings)", o.name)
    } else {
        o.name.clone()
    }
}

#[derive(Clone, Debug, Default)]
pub struct SurfaceHost {
    library: Library,
    /// One per mapping of the active configuration, runtime only.
    states: Vec<MappingState>,
    /// The first track strip 0 points at.
    bank: usize,
    pending: Vec<Pending>,
}

impl SurfaceHost {
    /// The library from the settings folder `dir`; the default one when there is none.
    pub fn load(dir: &Path) -> Self {
        let library = std::fs::read_to_string(dir.join(MAP_FILE))
            .map(|t| library_from_json(&t))
            .unwrap_or_default();
        let mut h = Self {
            library,
            ..Self::default()
        };
        h.reset_states();
        h
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(MAP_FILE), library_to_json(&self.library))
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// The active configuration: what the hardware drives now.
    pub fn map(&self) -> &Map {
        self.library.active_map()
    }

    fn reset_states(&mut self) {
        self.states = vec![MappingState::default(); self.map().mappings.len()];
    }

    /// The active configuration replaced. The caller publishes the claims and saves.
    pub fn set_map(&mut self, map: Map) {
        *self.library.active_map_mut() = map;
        self.reset_states();
    }

    pub fn set_strip_count(&mut self, count: i32) {
        let mut m = self.map().clone();
        m.strip_count = count.clamp(1, 64);
        self.set_map(m);
    }

    /// Configuration `index` made the live one; false when it already is or is none. The caller
    /// flushes the pending commits first: they belong to the one being left.
    pub fn set_active(&mut self, index: usize) -> bool {
        if index >= self.library.len() || index == self.library.active_index() {
            return false;
        }
        self.library.active = index as i32;
        self.reset_states();
        true
    }

    /// An empty configuration, made the live one.
    pub fn add_configuration(&mut self, name: &str) {
        let fresh = Map {
            name: name.into(),
            ..Map::default()
        };
        self.library.active = self.library.add(fresh) as i32;
        self.reset_states();
    }

    pub fn duplicate_active(&mut self, name: &str) {
        let mut copy = self.map().clone();
        copy.name = name.into();
        self.library.active = self.library.add(copy) as i32;
        self.reset_states();
    }

    pub fn rename_active(&mut self, name: &str) {
        let i = self.library.active_index();
        let unique = self.library.unique_name(name, Some(i));
        self.library.active_map_mut().name = unique;
    }

    /// The live configuration removed; the last one is refused.
    pub fn remove_active(&mut self) -> bool {
        let removed = self.library.remove_at(self.library.active_index());
        if removed {
            self.reset_states();
        }
        removed
    }

    /// The live configuration pointed at a MIDI input, or at any of them for "".
    pub fn set_surface_device(&mut self, name: &str) -> bool {
        if self.map().device == name {
            return false;
        }
        self.library.active_map_mut().device = name.into();
        true
    }

    pub fn fold_device_overrides_in(&mut self) {
        self.library.active_map_mut().fold_device_overrides_in();
    }

    /// One per MIDI input the machine offers (`open` says whether the app has it), then every
    /// device the configuration or one of its mappings names that is not plugged in.
    pub fn device_options(
        &self,
        available: &[String],
        open: &dyn Fn(&str) -> bool,
    ) -> Vec<DeviceOption> {
        let mut out: Vec<DeviceOption> = available
            .iter()
            .map(|n| DeviceOption {
                name: n.clone(),
                present: true,
                open: open(n),
            })
            .collect();
        let map = self.map();
        for name in std::iter::once(&map.device).chain(map.mappings.iter().map(|m| &m.device)) {
            if !name.is_empty() && !out.iter().any(|o| &o.name == name) {
                out.push(DeviceOption {
                    name: name.clone(),
                    present: false,
                    open: false,
                });
            }
        }
        out
    }

    /// Configuration `index` as a file: the single-map form this format replaced, so one can be
    /// handed to somebody with the same controller.
    pub fn export_configuration(&self, index: usize) -> Option<String> {
        let map = self.library.configurations.get(index)?;
        Some(json::to_string(&map_to_value(map), json::Spacing::Pretty))
    }

    /// Every configuration in `text` (one map, or a whole library) added, the first made live;
    /// its index, or None for a file that is not ours.
    pub fn import(&mut self, text: &str) -> Option<usize> {
        let v = json::parse(text).ok()?;
        if !v.is_object() || !(v.has_property("mappings") || v.has_property("configurations")) {
            return None;
        }
        let first = self.library.len();
        for m in library_from_value(&v).configurations {
            self.library.add(m);
        }
        self.library.active = first as i32;
        self.reset_states();
        Some(first)
    }

    /// What the claim table holds: (source slot, key) per mapping, a mapping on any device on
    /// every source, one naming a device on that device's slot, one naming a device that is not
    /// there on none (unplugging a controller must not start stealing its CC from another).
    pub fn claims(&self, sources: &[String]) -> Vec<(usize, i32)> {
        let map = self.map();
        let mut out = Vec::new();
        for m in &map.mappings {
            let key = claim_key(&m.address);
            if key < 0 {
                continue;
            }
            let device = map.device_of(m);
            if device.is_empty() {
                out.extend((0..sources.len()).map(|s| (s, key)));
            } else if let Some(s) = sources.iter().position(|n| n == device) {
                out.push((s, key));
            }
        }
        out
    }

    /// A message from `device`: its monitor line, and what the mapping bound to it does.
    /// `current` reads a target's model value (pickup and the relative modes start from it).
    pub fn receive(
        &mut self,
        device: &str,
        bytes: &[u8],
        current: &dyn Fn(&Target) -> f32,
    ) -> Received {
        let address = address_of(bytes);
        if !address.is_valid() {
            return Received::default();
        }
        let monitored = Some(Monitored {
            device: device.into(),
            address,
            raw: raw_value(bytes),
        });
        let map = self.library.active_map();
        let Some(i) = map
            .find_index(device, &address)
            .filter(|i| *i < self.states.len())
        else {
            return Received {
                monitored,
                action: None,
            };
        };
        let m = &map.mappings[i];
        let a = resolve(m, bytes, current(&m.target), &mut self.states[i]);
        Received {
            monitored,
            action: (a.kind != TargetKind::None).then_some(a),
        }
    }

    pub fn bank(&self) -> usize {
        self.bank
    }

    /// The bank moved by `banks` banks of the configuration's strip count, held to the tracks there
    /// are; every pickup starts over (a knob now describes another track).
    pub fn bank_by(&mut self, banks: i32, tracks: usize) {
        let step = self.map().strip_count.max(1) as i64;
        let limit = tracks.saturating_sub(1) as i64;
        self.bank = (self.bank as i64 + i64::from(banks) * step).clamp(0, limit) as usize;
        self.reset_states();
    }

    /// The track strip `strip` points at, among `tracks` (the master left out: it is a target of
    /// its own); None past the end.
    pub fn strip_track(&self, tracks: &[Uuid], strip: i32) -> Option<Uuid> {
        let s = usize::try_from(strip).ok()?;
        tracks.get(self.bank + s).copied()
    }

    /// A move written live, to become an undo step once the control has sat still.
    pub fn schedule_commit(&mut self, track: TrackRef, kind: TargetKind, value: f32, now: Instant) {
        match self
            .pending
            .iter_mut()
            .find(|p| p.commit.track == track && p.commit.kind == kind)
        {
            Some(p) => {
                p.commit.value = value;
                p.last_move = now;
            }
            None => self.pending.push(Pending {
                commit: Commit { track, kind, value },
                last_move: now,
            }),
        }
    }

    /// The moves whose pause is over (every one with `force`), taken.
    pub fn due_commits(&mut self, now: Instant, force: bool) -> Vec<Commit> {
        let (due, keep): (Vec<Pending>, Vec<Pending>) = self
            .pending
            .drain(..)
            .partition(|p| force || now.duration_since(p.last_move) >= COMMIT_DELAY);
        self.pending = keep;
        due.into_iter().map(|p| p.commit).collect()
    }

    /// When the next pause is over: the loop's wake-up while a control was just moved.
    pub fn next_commit_at(&self) -> Option<Instant> {
        self.pending
            .iter()
            .map(|p| p.last_move + COMMIT_DELAY)
            .min()
    }
}
