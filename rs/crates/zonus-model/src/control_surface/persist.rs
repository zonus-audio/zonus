//! A control-surface library as `midicontrol.json` keeps it (the persistence half of the C++
//! `ControlSurface.h`), beside `ui.json` in the user's settings: a controller belongs to a desk,
//! not to a song.
//!
//! Every enum goes out as a NAME, never its integer: an integer is a promise nobody reorders the
//! enum, and it breaks silently -- every saved fader becomes a pan. A name this build does not know
//! drops its mapping and the rest loads. One configuration serialises to exactly the single-map
//! file this format replaced, so an export is `map_to_value` and an import reads either shape.

use zonus_box::{Object, Value, json};

use super::{
    AddressKind, ButtonMode, Library, Map, Mapping, Takeover, TargetKind, ValueMode,
    is_track_target,
};

pub fn address_kind_name(k: AddressKind) -> &'static str {
    match k {
        AddressKind::Controller => "cc",
        AddressKind::Note => "note",
        AddressKind::PitchBend => "bend",
        AddressKind::ProgramChange => "prog",
        AddressKind::ChannelPressure => "chpress",
        AddressKind::None => "",
    }
}

pub fn address_kind_from_name(s: &str) -> AddressKind {
    match s {
        "cc" => AddressKind::Controller,
        "note" => AddressKind::Note,
        "bend" => AddressKind::PitchBend,
        "prog" => AddressKind::ProgramChange,
        "chpress" => AddressKind::ChannelPressure,
        _ => AddressKind::None,
    }
}

pub fn target_kind_name(k: TargetKind) -> &'static str {
    match k {
        TargetKind::Command => "command",
        TargetKind::TrackGain => "trackGain",
        TargetKind::TrackPan => "trackPan",
        TargetKind::TrackMute => "trackMute",
        TargetKind::TrackSolo => "trackSolo",
        TargetKind::TrackArm => "trackArm",
        TargetKind::TrackSelect => "trackSelect",
        TargetKind::MasterGain => "masterGain",
        TargetKind::BankLeft => "bankLeft",
        TargetKind::BankRight => "bankRight",
        TargetKind::SendCc => "sendCc",
        TargetKind::None => "",
    }
}

pub fn target_kind_from_name(s: &str) -> TargetKind {
    match s {
        "command" => TargetKind::Command,
        "trackGain" => TargetKind::TrackGain,
        "trackPan" => TargetKind::TrackPan,
        "trackMute" => TargetKind::TrackMute,
        "trackSolo" => TargetKind::TrackSolo,
        "trackArm" => TargetKind::TrackArm,
        "trackSelect" => TargetKind::TrackSelect,
        "masterGain" => TargetKind::MasterGain,
        "bankLeft" => TargetKind::BankLeft,
        "bankRight" => TargetKind::BankRight,
        "sendCc" => TargetKind::SendCc,
        _ => TargetKind::None,
    }
}

pub fn value_mode_name(m: ValueMode) -> &'static str {
    match m {
        ValueMode::Relative2s => "relative2s",
        ValueMode::RelativeSignBit => "relativeSignBit",
        ValueMode::RelativeOffset => "relativeOffset",
        ValueMode::Absolute => "absolute",
    }
}

pub fn value_mode_from_name(s: &str) -> ValueMode {
    match s {
        "relative2s" => ValueMode::Relative2s,
        "relativeSignBit" => ValueMode::RelativeSignBit,
        "relativeOffset" => ValueMode::RelativeOffset,
        _ => ValueMode::Absolute,
    }
}

/// One configuration, as `toVar (const Map&)` writes it.
pub fn map_to_value(map: &Map) -> Value {
    let mappings: Vec<Value> = map
        .mappings
        .iter()
        .map(|m| {
            let mut o = Object::new()
                .with("device", m.device.as_str())
                .with("kind", address_kind_name(m.address.kind))
                .with("channel", m.address.channel)
                .with("number", m.address.number)
                .with("target", target_kind_name(m.target.kind));
            if m.target.kind == TargetKind::Command {
                o = o.with("command", m.target.command_id);
            }
            if is_track_target(m.target.kind) {
                o = o.with("strip", m.target.strip);
            }
            if m.target.kind == TargetKind::SendCc {
                o = o
                    .with("cc", m.target.cc_number)
                    .with("ccChannel", m.target.cc_channel);
            }
            Value::from(
                o.with("value", value_mode_name(m.value_mode))
                    .with(
                        "button",
                        if m.button_mode == ButtonMode::Direct {
                            "direct"
                        } else {
                            "toggle"
                        },
                    )
                    .with(
                        "takeover",
                        if m.takeover == Takeover::Pickup {
                            "pickup"
                        } else {
                            "jump"
                        },
                    ),
            )
        })
        .collect();
    Object::new()
        .with("name", map.name.as_str())
        .with("device", map.device.as_str())
        .with("stripCount", map.strip_count)
        .with("mappings", Value::from(mappings))
        .into()
}

/// A configuration naming no controller while EVERY mapping names the same one is the file this
/// format replaced, so the configuration adopts it. Safe because `device_of` answers the same for
/// every mapping before and after; one mapping with an EMPTY device means any device and calls it
/// off, since adopting would narrow it.
pub fn adopt_common_device(map: &mut Map) {
    if !map.device.is_empty() {
        return;
    }
    let Some(first) = map.mappings.first().map(|m| m.device.clone()) else {
        return;
    };
    if first.is_empty() || map.mappings.iter().any(|m| m.device != first) {
        return;
    }
    map.device = first;
    map.fold_device_overrides_in();
}

/// Reads what `map_to_value` wrote. A mapping whose address or target this build does not know is
/// SKIPPED, not defaulted: a mapping bound to nothing would sit in the table looking bound.
pub fn map_from_value(v: &Value) -> Map {
    let mut map = Map::default();
    if !v.is_object() {
        return map;
    }
    let name = v.get("name").to_text();
    if !name.is_empty() {
        map.name = name;
    }
    map.device = v.get("device").to_text();
    map.strip_count = if v.has_property("stripCount") {
        v.get("stripCount").to_int()
    } else {
        8
    }
    .clamp(1, 64);
    for o in v.get("mappings").as_array().unwrap_or_default() {
        if !o.is_object() {
            continue;
        }
        let mut m = Mapping {
            device: o.get("device").to_text(),
            ..Mapping::default()
        };
        m.address.kind = address_kind_from_name(&o.get("kind").to_text());
        m.address.channel = o.get("channel").to_int().clamp(1, 16);
        m.address.number = o.get("number").to_int().clamp(0, 127);
        m.target.kind = target_kind_from_name(&o.get("target").to_text());
        m.target.command_id = o.get("command").to_int();
        m.target.strip = o.get("strip").to_int().max(0);
        m.target.cc_number = o.get("cc").to_int().clamp(0, 127);
        m.target.cc_channel = if o.has_property("ccChannel") {
            o.get("ccChannel").to_int()
        } else {
            1
        }
        .clamp(1, 16);
        m.value_mode = value_mode_from_name(&o.get("value").to_text());
        // "momentary" is what this mode was called before it was renamed.
        let button = o.get("button").to_text();
        m.button_mode = if button == "direct" || button == "momentary" {
            ButtonMode::Direct
        } else {
            ButtonMode::Toggle
        };
        m.takeover = if o.get("takeover").to_text() == "pickup" {
            Takeover::Pickup
        } else {
            Takeover::Jump
        };
        if m.address.kind == AddressKind::None || m.target.kind == TargetKind::None {
            continue;
        }
        if m.target.kind == TargetKind::Command && m.target.command_id == 0 {
            continue; // a command id this build no longer has
        }
        map.mappings.push(m);
    }
    adopt_common_device(&mut map);
    map
}

/// The whole library, as `midicontrol.json` holds it.
pub fn library_to_value(lib: &Library) -> Value {
    let configurations: Vec<Value> = lib.configurations.iter().map(map_to_value).collect();
    Object::new()
        .with("active", lib.active_index() as i32)
        .with("configurations", Value::from(configurations))
        .into()
}

/// Reads the library, or the single-map file that came before it (still the export format of one
/// configuration). Names come back unique, and it is never empty.
pub fn library_from_value(v: &Value) -> Library {
    let mut lib = Library {
        configurations: Vec::new(),
        active: 0,
    };
    if let Some(arr) = v.get("configurations").as_array() {
        lib.configurations = arr.iter().map(map_from_value).collect();
    } else if v.is_object() {
        lib.configurations.push(map_from_value(v));
    }
    if lib.configurations.is_empty() {
        lib.configurations.push(Map::default());
    }
    for i in 1..lib.len() {
        let name = lib.configurations[i].name.clone();
        lib.configurations[i].name = lib.unique_name(&name, Some(i));
    }
    lib.active = v.get("active").to_int().clamp(0, lib.len() as i32 - 1);
    lib
}

/// `midicontrol.json`'s text.
pub fn library_to_json(lib: &Library) -> String {
    json::to_string(&library_to_value(lib), json::Spacing::Pretty)
}

pub fn library_from_json(text: &str) -> Library {
    library_from_value(&json::parse_or_void(text))
}
