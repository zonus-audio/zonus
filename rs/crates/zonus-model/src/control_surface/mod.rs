//! Driving the app from a hardware MIDI controller (the C++ `model/ControlSurface.h`): what an
//! incoming message is bound to, and what it therefore MEANS. Pure values and pure functions -- no
//! engine, no project, no window -- so every rule is checkable.
//!
//! The two facts the shapes here are for: a hardware BUTTON invokes an application COMMAND (the
//! registry the menus, toolbars and key mappings read, so every verb is mappable the day it is
//! added); what a command cannot express is a VALUE and a STRIP, so faders, pans and the per-strip
//! switches are a second family of targets.
//!
//! The claim-table key is minted HERE (`claim_key`), and the engine's MIDI-thread gate computes it
//! from the raw message through `address_of` and the same function: two derivations of one key is a
//! claim published for an address nothing matches -- a mapping that silently does nothing.
//!
//! Persistence is `persist.rs`, what a message means is `decode.rs`.

mod decode;
mod persist;

pub use decode::*;
pub use persist::*;

/// What the hardware sends. `channel` is 1..16. `number` is the controller or note number; pitch
/// bend and channel pressure have one per channel, so theirs is 0. Note-OFF is not a kind: a button
/// sending note-on/note-off is ONE address, and the off is its release.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AddressKind {
    #[default]
    None,
    Controller,
    Note,
    PitchBend,
    ProgramChange,
    ChannelPressure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    pub kind: AddressKind,
    pub channel: i32,
    pub number: i32,
}

impl Default for Address {
    fn default() -> Self {
        Self {
            kind: AddressKind::None,
            channel: 1,
            number: 0,
        }
    }
}

impl Address {
    pub fn is_valid(&self) -> bool {
        self.kind != AddressKind::None
    }
}

/// The claim table's kinds, in its order (C++ `ControlClaimSet::Kind`).
pub const CLAIM_KINDS: i32 = 5;
/// Keys a source's claim table holds: every (kind, channel, number).
pub const CLAIM_KEYS: usize = (CLAIM_KINDS * 16 * 128) as usize;

/// The claim-table key of an explicit address, or -1 when it is not one.
pub fn claim_key(a: &Address) -> i32 {
    let kind = match a.kind {
        AddressKind::Controller => 0,
        AddressKind::Note => 1,
        AddressKind::PitchBend => 2,
        AddressKind::ProgramChange => 3,
        AddressKind::ChannelPressure => 4,
        AddressKind::None => return -1,
    };
    if !(1..=16).contains(&a.channel) || !(0..=127).contains(&a.number) {
        return -1;
    }
    (kind * 16 + (a.channel - 1)) * 128 + a.number
}

/// True when the address carries a continuous value worth putting on a fader: a bend, a controller
/// and channel pressure are positions; a note and a program change are events.
pub fn is_continuous(k: AddressKind) -> bool {
    matches!(
        k,
        AddressKind::Controller | AddressKind::PitchBend | AddressKind::ChannelPressure
    )
}

/// What it does. `Command` carries a command id; the per-strip kinds a strip (0-based within the
/// bank); `MasterGain` and the bank verbs neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TargetKind {
    #[default]
    None,
    Command,
    TrackGain,
    TrackPan,
    TrackMute,
    TrackSolo,
    TrackArm,
    TrackSelect,
    MasterGain,
    BankLeft,
    BankRight,
    /// A controller onto the DAW's internal control-surface MIDI source. The surface answers
    /// "which physical control sends CC X", a fact about the hardware that travels between
    /// projects; what CC X does is the project's business (a track's MIDI input, an automation
    /// lane). Naming a parameter here put one project's identifiers inside a configuration meant to
    /// outlive it, which is why that target is gone.
    SendCc,
}

pub fn is_track_target(k: TargetKind) -> bool {
    matches!(
        k,
        TargetKind::TrackGain
            | TargetKind::TrackPan
            | TargetKind::TrackMute
            | TargetKind::TrackSolo
            | TargetKind::TrackArm
            | TargetKind::TrackSelect
    )
}

/// True for a target that wants a position rather than a push.
pub fn is_continuous_target(k: TargetKind) -> bool {
    matches!(
        k,
        TargetKind::TrackGain | TargetKind::TrackPan | TargetKind::MasterGain | TargetKind::SendCc
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    /// `Command`.
    pub command_id: i32,
    /// 0-based strip within the bank, for the per-track kinds.
    pub strip: i32,
    /// `SendCc`: two plain numbers and nothing from any project.
    pub cc_number: i32,
    pub cc_channel: i32,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            kind: TargetKind::None,
            command_id: 0,
            strip: 0,
            cc_number: 1,
            cc_channel: 1,
        }
    }
}

/// How a continuous control's bytes are read. The relative encodings differ only in how a
/// decrement is written; a relative encoder has nothing to pick up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ValueMode {
    #[default]
    Absolute,
    /// 1..63 = +n, 65..127 = n - 128 (127 = -1).
    Relative2s,
    /// 1..63 = +n, 65..127 = -(n - 64) (127 = -63).
    RelativeSignBit,
    /// n - 64 (0 = -64, 127 = +63).
    RelativeOffset,
}

/// What a hardware button does to a switch (mute, solo, arm). There are two kinds of button and one
/// message cannot tell them apart: a momentary one sends on and off per push, a latching one one
/// message per push. `Toggle` flips on each press (momentary buttons, pads); `Direct` takes the
/// button's own value (latching buttons; on a momentary one it is "on while held").
///
/// `Direct` was called `momentary` first, and the name cost real time: a latching button on
/// `Toggle` changes state every OTHER push, and nothing in "Toggle / Momentary" says the fix is the
/// mode called Momentary. The old name still loads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonMode {
    #[default]
    Toggle,
    Direct,
}

/// The button mode a newly learned control starts on: a NOTE is a held key, so `Toggle`; a CC
/// button `Direct`, because its wrong case is visible where `Toggle`'s is silent.
pub fn default_button_mode_for(k: AddressKind) -> ButtonMode {
    if k == AddressKind::Note {
        ButtonMode::Toggle
    } else {
        ButtonMode::Direct
    }
}

/// What an ABSOLUTE control does when the hardware and the model disagree (a bank change, an undo,
/// a mouse drag): `Jump` (the default -- a first-time user who moves a fader and sees nothing
/// decides it is broken) or `Pickup`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Takeover {
    #[default]
    Jump,
    Pickup,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mapping {
    /// A MIDI input NAME, as a track's source is; empty inherits the configuration's.
    pub device: String,
    pub address: Address,
    pub target: Target,
    pub value_mode: ValueMode,
    pub button_mode: ButtonMode,
    pub takeover: Takeover,
}

/// Per-mapping RUNTIME state, not persisted: whether pickup has caught up, and where the hardware
/// was last seen (so a fast sweep stepping over the model value still crosses it). `last_raw` -1
/// is "never seen", so the first message after a bank change cannot read as a crossing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MappingState {
    pub caught_up: bool,
    pub last_raw: i32,
}

impl Default for MappingState {
    fn default() -> Self {
        Self {
            caught_up: false,
            last_raw: -1,
        }
    }
}

/// One CONFIGURATION: a named set of mappings, the controller they are for, and how far the bank
/// verbs move. Named because a desk is used for more than one kind of work. `device` empty on both
/// the configuration and a mapping means ANY device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    pub name: String,
    pub device: String,
    pub mappings: Vec<Mapping>,
    pub strip_count: i32,
}

impl Default for Map {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            device: String::new(),
            mappings: Vec::new(),
            strip_count: 8,
        }
    }
}

impl Map {
    /// Which hardware a mapping listens to: its own if it names one, else the configuration's. ONE
    /// function, because the lookup and the claim publisher both ask it.
    pub fn device_of<'a>(&'a self, m: &'a Mapping) -> &'a str {
        if m.device.is_empty() {
            &self.device
        } else {
            &m.device
        }
    }

    /// Some mapping names a device of its own.
    pub fn has_device_overrides(&self) -> bool {
        self.mappings.iter().any(|m| !m.device.is_empty())
    }

    /// The mapping for an incoming address from `device`, by index. An EFFECTIVE device that is
    /// empty matches any device.
    pub fn find_index(&self, device: &str, a: &Address) -> Option<usize> {
        self.mappings.iter().position(|m| {
            m.address == *a && {
                let want = self.device_of(m);
                want.is_empty() || want == device
            }
        })
    }

    pub fn find(&self, device: &str, a: &Address) -> Option<&Mapping> {
        self.find_index(device, a).map(|i| &self.mappings[i])
    }

    /// The mapping with exactly this own device and address.
    pub fn index_of(&self, device: &str, a: &Address) -> Option<usize> {
        self.mappings
            .iter()
            .position(|m| m.address == *a && m.device == device)
    }

    /// Adds, or REPLACES the mapping on that address: learning a knob twice re-binds it.
    pub fn set(&mut self, m: Mapping) {
        match self.index_of(&m.device, &m.address) {
            Some(i) => self.mappings[i] = m,
            None => self.mappings.push(m),
        }
    }

    pub fn remove_at(&mut self, index: usize) {
        if index < self.mappings.len() {
            self.mappings.remove(index);
        }
    }

    /// Every mapping gives up its own device and inherits the configuration's ("bind every mapping
    /// to ..." -- a new controller, or a port back under another name).
    pub fn fold_device_overrides_in(&mut self) {
        for m in &mut self.mappings {
            m.device.clear();
        }
    }
}

/// Binds mapping `index` to the address that just arrived from `device` (C++ `learnInto`). The
/// device is the interesting decision: a configuration naming no controller and binding nothing
/// else ADOPTS this one; one from the controller the configuration names leaves the mapping
/// inheriting; anything else is a second device, stamped on the mapping. A configuration
/// deliberately on "any device" keeps a new row device-less too -- told apart from one that has not
/// chosen yet by what the OTHER mappings say. The read defaults follow from what the hardware is.
pub fn learn_into(map: &mut Map, index: usize, device: &str, a: &Address) {
    if index >= map.mappings.len() || !a.is_valid() {
        return;
    }
    let others = map.mappings.iter().enumerate().filter(|(i, _)| *i != index);
    let anything_else_bound = others.clone().any(|(_, m)| m.address.is_valid());
    let anything_else_stamped = others.clone().any(|(_, m)| !m.device.is_empty());
    let own = if map.device.is_empty() {
        if !anything_else_bound {
            map.device = device.to_string(); // the first thing learned names the surface
        }
        if map.device.is_empty() && anything_else_stamped {
            device.to_string()
        } else {
            String::new()
        }
    } else if device == map.device {
        String::new()
    } else {
        device.to_string()
    };
    let m = &mut map.mappings[index];
    m.device = own;
    m.address = *a;
    if !is_continuous(a.kind) {
        m.value_mode = ValueMode::Absolute;
    }
    m.button_mode = default_button_mode_for(a.kind);
}

/// Every configuration a user has, and which is live. Never empty: a fresh one holds "Default",
/// and the last one cannot be removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub configurations: Vec<Map>,
    pub active: i32,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            configurations: vec![Map::default()],
            active: 0,
        }
    }
}

impl Library {
    pub fn len(&self) -> usize {
        self.configurations.len()
    }
    pub fn is_empty(&self) -> bool {
        self.configurations.is_empty()
    }
    pub fn active_index(&self) -> usize {
        (self.active.max(0) as usize).min(self.len().saturating_sub(1))
    }
    pub fn active_map(&self) -> &Map {
        &self.configurations[self.active_index()]
    }
    pub fn active_map_mut(&mut self) -> &mut Map {
        let i = self.active_index();
        &mut self.configurations[i]
    }
    pub fn names(&self) -> Vec<String> {
        self.configurations.iter().map(|m| m.name.clone()).collect()
    }

    /// `base`, or `base 2`, `base 3`...: the first nothing else is called. `ignore` is the row being
    /// renamed, which may keep its name.
    pub fn unique_name(&self, base: &str, ignore: Option<usize>) -> String {
        let trimmed = base.trim();
        let wanted = if trimmed.is_empty() {
            "Untitled"
        } else {
            trimmed
        };
        let taken = |n: &str| {
            self.configurations
                .iter()
                .enumerate()
                .any(|(i, m)| Some(i) != ignore && m.name == n)
        };
        if !taken(wanted) {
            return wanted.to_string();
        }
        (2..1000)
            .map(|n| format!("{wanted} {n}"))
            .find(|c| !taken(c))
            .unwrap_or_else(|| wanted.to_string())
    }

    pub fn add(&mut self, mut m: Map) -> usize {
        m.name = self.unique_name(&m.name, None);
        self.configurations.push(m);
        self.len() - 1
    }

    /// Removes one; the last is REFUSED. Whatever takes the removed row's place becomes active (the
    /// bottom row has nothing to take its place, so there the index comes back one).
    pub fn remove_at(&mut self, index: usize) -> bool {
        if self.len() <= 1 || index >= self.len() {
            return false;
        }
        self.configurations.remove(index);
        let a = if self.active > index as i32 {
            self.active - 1
        } else {
            self.active
        };
        self.active = a.clamp(0, self.len() as i32 - 1);
        true
    }
}
