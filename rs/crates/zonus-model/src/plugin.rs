//! What a Device box holds of a hosted plug-in and of a device's state, as `docs/project-format.md`
//! writes them: [`PluginRef`] under `plugin`, [`DeviceState`] under `state`.
//!
//! The model names no plug-in format and calls no host. The engine turns these into the host's own
//! types and back.

use zonus_box::{BoxData, Object, Value};

use crate::base64;
use crate::schema::key;

/// A hosted plug-in as a project names it. `format` and `id` say which one it is, `version` picks
/// among several installed files that offer it, `name` and `vendor` are shown when none does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginRef {
    /// `clap`, `vst3`, `au`, `lv2` or `jsfx`; `reaper` or `logic` for an imported plug-in that no
    /// installed one was found for, whose `id` is then in that program's words.
    pub format: String,
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
}

impl PluginRef {
    /// A reference without a vendor and version.
    pub fn new(format: &str, id: &str, name: &str) -> Self {
        Self {
            format: format.into(),
            id: id.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// The reference `value` holds; `None` when it does not say which plug-in it means.
    pub fn from_value(value: &Value) -> Option<Self> {
        value.as_object()?;
        let text = |k: &str| value.get(k).as_str().unwrap_or_default().to_string();
        let r = Self {
            format: text("format"),
            id: text("id"),
            name: text("name"),
            vendor: text("vendor"),
            version: text("version"),
        };
        (!r.is_empty()).then_some(r)
    }

    /// The plug-in of a Device box; `None` for a built-in device, or a damaged reference.
    pub fn of(device: &BoxData) -> Option<Self> {
        Self::from_value(device.get_ref(key::PLUGIN)?)
    }

    pub fn to_value(&self) -> Value {
        Object::new()
            .with("format", self.format.as_str())
            .with("id", self.id.as_str())
            .with("name", self.name.as_str())
            .with("vendor", self.vendor.as_str())
            .with("version", self.version.as_str())
            .into()
    }

    /// Whether it names no plug-in: without a format or an id.
    pub fn is_empty(&self) -> bool {
        self.format.is_empty() || self.id.is_empty()
    }

    /// Which plug-in it is as one text, `clap:com.example.gain`: for lists and messages, never
    /// stored.
    pub fn key(&self) -> String {
        format!("{}:{}", self.format, self.id)
    }

    /// Its name, else its [`key`](Self::key).
    pub fn display_name(&self) -> String {
        if self.name.is_empty() {
            self.key()
        } else {
            self.name.clone()
        }
    }
}

/// Whether a Device box holds a hosted plug-in (even one whose reference is damaged), rather than a
/// built-in device.
pub fn is_hosted(device: &BoxData) -> bool {
    device.has(key::PLUGIN)
}

/// A device's state: named parts of raw bytes. A part may be empty, which is not the same as a
/// missing one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceState {
    parts: Vec<(String, Vec<u8>)>,
}

impl DeviceState {
    /// The one part of a built-in device's state, and of most formats'.
    pub const DATA: &'static str = "data";

    /// A state of one [`DATA`](Self::DATA) part.
    pub fn of_data(bytes: impl Into<Vec<u8>>) -> Self {
        [(Self::DATA, bytes)].into_iter().collect()
    }

    /// The state `value` holds: no parts for an absent one, `None` for a damaged one.
    pub fn from_value(value: &Value) -> Option<Self> {
        if value.is_void() {
            return Some(Self::default());
        }
        value
            .as_object()?
            .iter()
            .map(|(name, part)| Some((name.to_string(), base64::decode(part.as_str()?)?)))
            .collect::<Option<Vec<_>>>()
            .map(|parts| Self { parts })
    }

    /// The state of a Device box, as [`from_value`](Self::from_value) reads it.
    pub fn of(device: &BoxData) -> Option<Self> {
        Self::from_value(&device.get(key::PLUGIN_STATE))
    }

    /// As a box keeps it: void for no parts.
    pub fn to_value(&self) -> Value {
        if self.is_empty() {
            return Value::Void;
        }
        self.iter()
            .fold(Object::new(), |o, (name, bytes)| {
                o.with(name, base64::encode(bytes).as_str())
            })
            .into()
    }

    /// Every part, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.parts.iter().map(|(n, b)| (n.as_str(), b.as_slice()))
    }

    /// The [`DATA`](Self::DATA) part; empty when there is none.
    pub fn data(&self) -> &[u8] {
        self.iter()
            .find(|(n, _)| *n == Self::DATA)
            .map_or(&[], |(_, b)| b)
    }

    /// Whether it has no parts.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The bytes of all parts together.
    pub fn byte_len(&self) -> usize {
        self.parts.iter().map(|(_, b)| b.len()).sum()
    }
}

impl<N: Into<String>, B: Into<Vec<u8>>> FromIterator<(N, B)> for DeviceState {
    fn from_iter<I: IntoIterator<Item = (N, B)>>(parts: I) -> Self {
        Self {
            parts: parts
                .into_iter()
                .map(|(n, b)| (n.into(), b.into()))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_box::json::{Spacing, parse, to_string};

    #[test]
    fn a_reference_and_a_state_are_written_as_the_format_describes() {
        let plugin = PluginRef {
            vendor: "Example".into(),
            version: "1.2.0".into(),
            ..PluginRef::new("clap", "com.example.gain", "Gain")
        };
        let text = to_string(&plugin.to_value(), Spacing::Compact);
        for part in [
            r#""format":"clap""#,
            r#""id":"com.example.gain""#,
            r#""name":"Gain""#,
            r#""vendor":"Example""#,
            r#""version":"1.2.0""#,
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        assert_eq!(PluginRef::from_value(&parse(&text).unwrap()), Some(plugin));

        let parts: [(&str, &[u8]); 2] = [("sliders", b""), ("data", b"ok")];
        let state: DeviceState = parts.into_iter().collect();
        let value = state.to_value();
        assert_eq!(value.get("data").to_text(), "b2s=");
        assert_eq!(
            value.get("sliders").as_str(),
            Some(""),
            "an empty part is kept"
        );
        assert_eq!(DeviceState::from_value(&value), Some(state));
        assert!(DeviceState::default().to_value().is_void());
    }

    #[test]
    fn what_does_not_fit_the_format_is_damaged_and_not_empty() {
        for text in [r#""AAEC""#, r#"{"data": "AAE"}"#, r#"{"data": 5}"#, "[]"] {
            assert_eq!(
                DeviceState::from_value(&parse(text).unwrap()),
                None,
                "{text}"
            );
        }
        assert_eq!(
            DeviceState::from_value(&Value::Void),
            Some(DeviceState::default())
        );
        for text in [r#""clap:x""#, r#"{"format": "clap"}"#, r#"{"id": "x"}"#] {
            assert_eq!(PluginRef::from_value(&parse(text).unwrap()), None, "{text}");
        }
    }
}
