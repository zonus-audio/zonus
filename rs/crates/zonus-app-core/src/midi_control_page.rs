//! Settings > MIDI Control (the C++ `ControlSurfacePanel`), without its widgets: which configuration
//! is live and which controller it is for; the monitor's line (what the hardware just sent, named --
//! the only way a mapping comes into existence is by learning it); Learn, Add (which arms Learn),
//! Remove; how far the bank moves; the mappings as rows; and the selected mapping's editor, with
//! only the controls that mean something for its target live. The edits go to the active map; the
//! app stores them through the host (`control_surface_host`).

use zonus_model::control_surface::{
    Address, AddressKind, ButtonMode, Map, Mapping, Takeover, Target, TargetKind, ValueMode,
    is_continuous_target, is_track_target, learn_into,
};

use crate::control_surface_host::{DeviceOption, device_item_text};

/// The targets in the order offered: `Command` first (it reaches every verb), the strip kinds
/// grouped as a mixer strip is.
pub const TARGETS: [(TargetKind, &str); 11] = [
    (TargetKind::Command, "Command\u{2026}"),
    (TargetKind::TrackGain, "Track volume"),
    (TargetKind::TrackPan, "Track pan"),
    (TargetKind::TrackMute, "Track mute"),
    (TargetKind::TrackSolo, "Track solo"),
    (TargetKind::TrackArm, "Track arm"),
    (TargetKind::TrackSelect, "Select track"),
    (TargetKind::MasterGain, "Master volume"),
    (TargetKind::BankLeft, "Bank left"),
    (TargetKind::BankRight, "Bank right"),
    (TargetKind::SendCc, "Send MIDI CC\u{2026}"),
];

/// Whether target `index` (into `TARGETS`) is Send MIDI CC, whose detail picks a controller.
pub fn is_send_cc(index: usize) -> bool {
    TARGETS
        .get(index)
        .is_some_and(|(k, _)| *k == TargetKind::SendCc)
}

pub const VALUE_MODES: [(ValueMode, &str); 4] = [
    (ValueMode::Absolute, "Absolute"),
    (ValueMode::Relative2s, "Relative (2's comp.)"),
    (ValueMode::RelativeSignBit, "Relative (signed bit)"),
    (ValueMode::RelativeOffset, "Relative (binary offset)"),
];

pub const BUTTON_MODES: [(ButtonMode, &str); 2] = [
    (ButtonMode::Toggle, "Toggle"),
    (ButtonMode::Direct, "Direct"),
];

pub const TAKEOVERS: [(Takeover, &str); 2] =
    [(Takeover::Jump, "Jump"), (Takeover::Pickup, "Pickup")];

/// The monitor's line before anything has arrived.
pub const MONITOR_IDLE: &str = "Move a control on your MIDI controller\u{2026}";

/// A note named as the panel names it: sharps, middle C is C3.
fn note_text(n: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    if !(0..128).contains(&n) {
        return n.to_string();
    }
    format!("{}{}", NAMES[(n % 12) as usize], n / 12 - 2)
}

/// "CC 7 ch1", "Note C3 ch10": the list and the monitor name an address one way.
pub fn describe_address(a: &Address) -> String {
    match a.kind {
        AddressKind::Controller => format!("CC {} ch{}", a.number, a.channel),
        AddressKind::Note => format!("Note {} ch{}", note_text(a.number), a.channel),
        AddressKind::PitchBend => format!("Pitch bend ch{}", a.channel),
        AddressKind::ProgramChange => format!("Program {} ch{}", a.number, a.channel),
        AddressKind::ChannelPressure => format!("Aftertouch ch{}", a.channel),
        AddressKind::None => "(not learned)".into(),
    }
}

/// "Track volume  (strip 2 = Bass)": a strip's number AND the track it points at now, since the
/// binding moves with the bank.
pub fn describe_target(
    t: &Target,
    command: &dyn Fn(i32) -> Option<String>,
    strip_track: &dyn Fn(i32) -> Option<String>,
) -> String {
    match t.kind {
        TargetKind::Command => command(t.command_id).unwrap_or_else(|| "(unknown command)".into()),
        TargetKind::SendCc => format!(
            "CC {}  (ch {})  \u{2192}  Control Surface",
            t.cc_number, t.cc_channel
        ),
        k => match TARGETS.iter().find(|(kind, _)| *kind == k) {
            None => "(nothing)".into(),
            Some((_, name)) if !is_track_target(k) => name.to_string(),
            Some((_, name)) => {
                let mut s = format!("{name}  (strip {}", t.strip + 1);
                if let Some(track) = strip_track(t.strip) {
                    s += &format!(" = {track}");
                }
                s + ")"
            }
        },
    }
}

/// One mapping as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingRow {
    pub address: String,
    pub learned: bool,
    /// The EFFECTIVE device: its own, else the configuration's, else "(any device)".
    pub device: String,
    /// It names a device of its own: the exception, drawn so it shows.
    pub own_device: bool,
    pub target: String,
}

/// The selected mapping's editor: each choice an index into its list, and which are live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingEditor {
    /// 0 is "(configuration)"; 1.. index the device options.
    pub from: usize,
    pub target: usize,
    pub detail: String,
    pub detail_live: bool,
    /// 1-based.
    pub strip: i32,
    pub strip_live: bool,
    pub value_mode: usize,
    pub value_live: bool,
    pub button_mode: usize,
    pub button_live: bool,
    pub takeover: usize,
    pub takeover_live: bool,
}

/// The editor's controls for mapping `m`: live only where they mean something for its target.
pub fn editor_for(
    m: &Mapping,
    options: &[DeviceOption],
    detail: impl FnOnce(&Target) -> String,
) -> MappingEditor {
    let k = m.target.kind;
    let continuous = is_continuous_target(k);
    let picks = matches!(k, TargetKind::Command | TargetKind::SendCc);
    MappingEditor {
        from: if m.device.is_empty() {
            0
        } else {
            options
                .iter()
                .position(|o| o.name == m.device)
                .map_or(0, |i| i + 1)
        },
        target: TARGETS.iter().position(|(t, _)| *t == k).unwrap_or(0),
        detail: if picks {
            detail(&m.target)
        } else {
            "(nothing to pick)".into()
        },
        detail_live: picks,
        strip: m.target.strip + 1,
        strip_live: is_track_target(k),
        value_mode: VALUE_MODES
            .iter()
            .position(|(v, _)| *v == m.value_mode)
            .unwrap_or(0),
        value_live: continuous,
        button_mode: BUTTON_MODES
            .iter()
            .position(|(b, _)| *b == m.button_mode)
            .unwrap_or(0),
        button_live: matches!(
            k,
            TargetKind::TrackMute | TargetKind::TrackSolo | TargetKind::TrackArm
        ),
        takeover: TAKEOVERS
            .iter()
            .position(|(t, _)| *t == m.takeover)
            .unwrap_or(0),
        // Not on a relative control (nothing to catch up to) nor on a remap (nothing on the far end).
        takeover_live: continuous && m.value_mode == ValueMode::Absolute && k != TargetKind::SendCc,
    }
}

/// The mappings as rows.
pub fn mapping_rows(map: &Map, describe: &dyn Fn(&Target) -> String) -> Vec<MappingRow> {
    map.mappings
        .iter()
        .map(|m| {
            let effective = map.device_of(m);
            MappingRow {
                address: describe_address(&m.address),
                learned: m.address.is_valid(),
                device: if effective.is_empty() {
                    "(any device)".into()
                } else {
                    effective.to_string()
                },
                own_device: !m.device.is_empty(),
                target: describe(&m.target),
            }
        })
        .collect()
}

/// The device choosers' items: the first means "any" (the configuration's) or "the
/// configuration's" (a mapping's).
pub fn device_items(first: &str, options: &[DeviceOption]) -> Vec<String> {
    std::iter::once(first.to_string())
        .chain(options.iter().map(device_item_text))
        .collect()
}

/// "Bank: tracks 1–8".
pub fn bank_text(bank: usize, strips: i32) -> String {
    let first = bank + 1;
    format!(
        "Bank: tracks {first}\u{2013}{}",
        first + strips.max(1) as usize - 1
    )
}

/// One change to the selected mapping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingEdit {
    /// An index into `TARGETS`.
    Target(usize),
    /// 0: the configuration's device; 1..: the device options.
    From(usize),
    /// 1-based.
    Strip(i32),
    ValueMode(usize),
    ButtonMode(usize),
    Takeover(usize),
    Command(i32),
    SendCc(i32),
}

/// `edit` made to mapping `index` of `map`; false when there is no such mapping or nothing changed.
pub fn edit_mapping(
    map: &mut Map,
    index: usize,
    edit: &MappingEdit,
    options: &[DeviceOption],
) -> bool {
    let Some(m) = map.mappings.get_mut(index) else {
        return false;
    };
    let before = m.clone();
    match edit {
        MappingEdit::Target(i) => {
            if let Some((k, _)) = TARGETS.get(*i) {
                m.target.kind = *k;
            }
        }
        MappingEdit::From(0) => m.device.clear(),
        MappingEdit::From(i) => {
            if let Some(o) = options.get(i - 1) {
                m.device = o.name.clone();
            }
        }
        MappingEdit::Strip(s) => m.target.strip = (s - 1).max(0),
        MappingEdit::ValueMode(i) => {
            if let Some((v, _)) = VALUE_MODES.get(*i) {
                m.value_mode = *v;
            }
        }
        MappingEdit::ButtonMode(i) => {
            if let Some((b, _)) = BUTTON_MODES.get(*i) {
                m.button_mode = *b;
            }
        }
        MappingEdit::Takeover(i) => {
            if let Some((t, _)) = TAKEOVERS.get(*i) {
                m.takeover = *t;
            }
        }
        MappingEdit::Command(id) => {
            m.target.kind = TargetKind::Command;
            m.target.command_id = *id;
        }
        MappingEdit::SendCc(cc) => {
            m.target.kind = TargetKind::SendCc;
            m.target.cc_number = (*cc).clamp(0, 127);
        }
    }
    *m != before
}

/// The page's own state: the row selected, Learn, the monitor's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiControlPage {
    pub selected: Option<usize>,
    pub learning: bool,
    pub monitor: String,
}

impl Default for MidiControlPage {
    fn default() -> Self {
        Self {
            selected: None,
            learning: false,
            monitor: MONITOR_IDLE.into(),
        }
    }
}

impl MidiControlPage {
    /// Add: a new row targeting a command, selected, with Learn armed (a row with no address does
    /// nothing, so the two halves of making a mapping are one gesture).
    pub fn add(&mut self, map: &mut Map) {
        map.mappings.push(Mapping {
            target: Target {
                kind: TARGETS[0].0,
                ..Target::default()
            },
            ..Mapping::default()
        });
        self.selected = Some(map.mappings.len() - 1);
        self.learning = true;
    }

    /// Remove: the selected row.
    pub fn remove(&mut self, map: &mut Map) -> bool {
        let Some(i) = self.selected.filter(|i| *i < map.mappings.len()) else {
            return false;
        };
        map.remove_at(i);
        self.selected = None;
        true
    }

    /// A message arrived from `device`: the monitor names it; with Learn on and a row selected, it
    /// becomes that row's address and Learn ends (one message: a button's release must not learn it
    /// again as something else). True when `map` changed.
    pub fn heard(&mut self, map: &mut Map, device: &str, a: &Address, raw: i32) -> bool {
        self.monitor = format!("{device}   {}   value {raw}", describe_address(a));
        let Some(i) = self
            .selected
            .filter(|i| self.learning && *i < map.mappings.len())
        else {
            return false;
        };
        learn_into(map, i, device, a);
        self.learning = false;
        true
    }
}
