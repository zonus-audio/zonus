//! Device edits, the batch they can run in, and the device types there are to insert.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AgentError, EditRequest, EditingResult, ProjectEdit, Sidechain};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeviceEdit {
    /// Insert a device by a type ID from list_device_types. Without an anchor it goes where the
    /// app's placement rules put it. Give at most one anchor, a device on the same track; the new
    /// device joins it in series.
    InsertDevice {
        track_id: Uuid,
        device_type_id: String,
        after_device_id: Option<Uuid>,
        before_device_id: Option<Uuid>,
        /// Parameter values by parameter ID, in the ranges of list_device_types. A plug-in's own
        /// ranges are in describe_device once it is inserted.
        params: Option<BTreeMap<String, f64>>,
        bypassed: Option<bool>,
    },
    /// Replace one device, missing or not, with one or more in series, after confirmation in Zonus.
    /// They take its position in the FX tree and its bypass. Its automation and sidechains go
    /// unless mapped here; the reply names what was dropped.
    ReplaceDevice {
        device_id: Uuid,
        /// The new devices in signal order.
        devices: Vec<NewDevice>,
        automation: Option<Vec<AutomationMapping>>,
        sidechains: Option<Vec<SidechainMapping>>,
    },
    /// Set a running device's parameter by the ID and native range in describe_device.
    SetParam {
        device_id: Uuid,
        param_id: String,
        value: f64,
    },
    /// Set several of a running device's parameters as one undo step. All are checked before any
    /// is written.
    SetParams {
        device_id: Uuid,
        /// Values by parameter ID, in the native ranges of describe_device.
        values: BTreeMap<String, f64>,
    },
    /// Load a local file into a device that takes one: an impulse response (WAV, AIFF or SDIR)
    /// into IR Player. The project keeps the content, not the path.
    LoadDeviceFile {
        device_id: Uuid,
        /// Absolute path of the file.
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct NewDevice {
    /// A type ID from list_device_types.
    pub device_type_id: String,
    /// Parameter values by parameter ID.
    pub params: Option<BTreeMap<String, f64>>,
    /// The replaced device's bypass when omitted.
    pub bypassed: Option<bool>,
}

/// Moves one automation lane of the replaced device to one of the new ones. Points keep their value
/// when both parameters show the same unit, otherwise their place on the parameter's range.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AutomationMapping {
    /// An entry of the replaced device's automation in describe_device: a parameter ID or "mix".
    pub from: String,
    /// Zero-based index into devices.
    pub to_device: usize,
    /// The new device's parameter ID, or "mix".
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SidechainMapping {
    /// The replaced device's sidechain input_index.
    pub from_input: i32,
    /// Zero-based index into devices.
    pub to_device: usize,
    pub to_input: i32,
}

/// What a replaced device had that its replacements did not take over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dropped {
    /// Automation lanes by parameter ID, or "mix".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidechains: Vec<Sidechain>,
    /// Settings of the device's slot that were not at their default: mix, muted, soloed,
    /// dry_muted, channels, all_outputs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum BatchRequest {
    /// Run project edits in order as one undo step with one refresh, all or none. Zonus asks once
    /// for every edit in the list that needs confirmation. An edit sees the earlier ones, but
    /// cannot name an ID that one of them creates.
    EditBatch { edits: Vec<BatchEdit> },
}

/// One edit of a batch: a tool call of the same name, its arguments beside `tool`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BatchEdit {
    Track(EditRequest),
    Project(ProjectEdit),
    Device(DeviceEdit),
}

/// The arguments are each tool's own schema, which a client already has: repeating thirty of them
/// here would double the tool list. The names come from the types.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for BatchEdit {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BatchEdit".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        fn names(schema: &serde_json::Value, out: &mut Vec<serde_json::Value>) {
            if let Some(name) = schema.pointer("/properties/tool/const") {
                out.push(name.clone());
            }
            for variant in ["oneOf", "anyOf"] {
                for schema in schema[variant].as_array().into_iter().flatten() {
                    names(schema, out);
                }
            }
        }
        let mut tools = Vec::new();
        for schema in [
            EditRequest::json_schema(generator),
            ProjectEdit::json_schema(generator),
            DeviceEdit::json_schema(generator),
        ] {
            names(schema.as_value(), &mut tools);
        }
        schemars::json_schema!({
            "type": "object",
            "description": "A tool's name in `tool`, and that tool's arguments beside it.",
            "properties": { "tool": { "type": "string", "enum": tools } },
            "required": ["tool"],
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchResult {
    pub changed: bool,
    /// What each edit did, in the order of the request.
    pub results: Vec<EditingResult>,
}

/// The edit of a batch that could not be made; none of them was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchFailure {
    /// Zero-based index into the batch.
    pub index: usize,
    pub error: AgentError,
}

/// A device or plug-in that insert_device accepts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceType {
    pub device_type_id: String,
    pub name: String,
    /// A built-in device's category, or "Instrument" or "Effect" for a plug-in.
    pub category: String,
    /// A plug-in's format; absent for a built-in device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_format: Option<String>,
    /// A built-in device's parameters, when the request named its type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Vec<ParameterType>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParameterType {
    pub id: String,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    #[serde(flatten)]
    pub display: ParameterDisplay,
}

/// How a parameter's values read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ParameterDisplay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// It takes whole numbers only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stepped: bool,
    /// The value of each named choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: f64,
    pub name: String,
}
