//! What the agent's device tools ask of the devices themselves: the types there are to insert,
//! their parameters and how those read, and the checks on the values a call gives.

use std::collections::BTreeMap;
use std::path::Path;

use zonus_agent_protocol::{Choice, DeviceType, ParameterDisplay, ParameterType};
use zonus_box::Uuid;
use zonus_engine::device_adapters::RunningDevices;
use zonus_engine::plugin_refs::host_ref;
use zonus_engine::runtime_devices::box_value;
use zonus_model::plugin::{self, PluginRef};
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_plugin_api::devices::{DeviceFactory, DeviceRequest};
use zonus_plugin_api::{ParamInfo, PluginInstance};

use super::AgentError;
use super::agent_project_edit::invalid;
use crate::plugin_menu::{PluginMenu, PluginMenuChoice};

/// A stepped parameter with more values than this lists no choices: it is a number.
const MAX_CHOICES: f64 = 64.0;

/// Reads a file into a built-in device's state: the device's type, the file, the state it has now;
/// the new state, or why not.
pub type FileLoader<'a> = &'a dyn Fn(&str, &Path, &[u8]) -> Result<Vec<u8>, String>;

/// The devices a call may reach. One per call: the instances it makes to read a type's parameters
/// go with it.
pub struct DeviceContext<'a> {
    menu: &'a PluginMenu,
    factory: &'a mut dyn DeviceFactory,
    running: RunningDevices,
    pub(super) load_file: FileLoader<'a>,
    fresh: BTreeMap<String, Box<dyn PluginInstance>>,
}

/// What makes a device: a built-in's registry id, or a plug-in.
pub(super) enum TypeRef {
    Native(String),
    Hosted(PluginRef),
}

impl TypeRef {
    /// The type ID the agent names it by.
    pub fn id(&self) -> String {
        match self {
            Self::Native(id) => id.clone(),
            Self::Hosted(plugin) => plugin.key(),
        }
    }

    pub fn hosted(&self) -> bool {
        matches!(self, Self::Hosted(_))
    }
}

/// A device's parameters as a check needs them.
pub(super) struct Params {
    pub hosted: bool,
    pub infos: Vec<ParamInfo>,
}

impl<'a> DeviceContext<'a> {
    pub fn new(
        menu: &'a PluginMenu,
        factory: &'a mut dyn DeviceFactory,
        running: RunningDevices,
        load_file: FileLoader<'a>,
    ) -> Self {
        Self {
            menu,
            factory,
            running,
            load_file,
            fresh: BTreeMap::new(),
        }
    }

    /// The menu's entry of a type ID.
    pub(super) fn choice(&self, id: &str) -> Result<PluginMenuChoice, AgentError> {
        let built_in = self.menu.built_in.iter().find(|entry| entry.id == id);
        let hosted = self
            .menu
            .hosted
            .iter()
            .find(|entry| entry.plugin.key() == id);
        built_in
            .cloned()
            .map(PluginMenuChoice::AddDevice)
            .or_else(|| hosted.cloned().map(PluginMenuChoice::AddPlugin))
            .ok_or_else(|| AgentError::UnknownDeviceType {
                device_type_id: id.into(),
            })
    }

    /// An instance of a type, made to be read and never played.
    pub(super) fn fresh(&mut self, wanted: &TypeRef) -> Result<&dyn PluginInstance, AgentError> {
        let id = wanted.id();
        if !self.fresh.contains_key(&id) {
            let made = match wanted {
                TypeRef::Hosted(plugin) => host_ref(plugin).and_then(|plugin| {
                    self.factory
                        .create(&DeviceRequest::Hosted { plugin: &plugin })
                }),
                TypeRef::Native(device_id) => {
                    self.factory.create(&DeviceRequest::Native { device_id })
                }
            }
            .map_err(|error| invalid(format!("The device {id} could not open: {error}")))?;
            self.fresh.insert(id.clone(), made);
        }
        Ok(self.fresh[&id].as_ref())
    }

    /// `f` on the device of a box as it plays, or on a fresh one of its type while nothing plays;
    /// None for a missing device.
    pub(super) fn with_device<R>(
        &mut self,
        project: &Project,
        device: Uuid,
        f: impl Fn(&dyn PluginInstance) -> R,
    ) -> Option<R> {
        let running = self.running.with_id(device, |d| {
            Some(match d.missing() {
                Some(_) => None,
                None => d.instance().map(&f),
            })
        });
        if let Some(answer) = running {
            return answer;
        }
        self.fresh(&type_of(project, device)?).ok().map(f)
    }

    /// Checks values for the device of a box and answers what the box stores for them.
    pub(super) fn check_values(
        &mut self,
        project: &Project,
        device_id: Uuid,
        values: &BTreeMap<String, f64>,
    ) -> Result<BTreeMap<String, f32>, AgentError> {
        let unknown = |param_id: &str| AgentError::UnknownParameter {
            device_id,
            param_id: param_id.into(),
        };
        let infos = self.with_device(project, device_id, |i| i.params());
        let params = Params {
            hosted: type_of(project, device_id).is_some_and(|t| t.hosted()),
            infos: infos.unwrap_or_default(),
        };
        params.stored(values, &unknown, &|info| AgentError::ParamOutOfRange {
            device_id,
            param_id: info.key.clone(),
        })
    }

    /// Checks values for a device about to be made.
    pub(super) fn check_new_values(
        &mut self,
        choice: &PluginMenuChoice,
        values: Option<&BTreeMap<String, f64>>,
    ) -> Result<BTreeMap<String, f32>, AgentError> {
        let Some(values) = values.filter(|values| !values.is_empty()) else {
            return Ok(BTreeMap::new());
        };
        let wanted = chosen_type(choice);
        let id = wanted.id();
        let params = Params {
            hosted: wanted.hosted(),
            infos: self.fresh(&wanted)?.params(),
        };
        params.stored(
            values,
            &|param| invalid(format!("The device {id} has no parameter “{param}”.")),
            &|info| {
                invalid(format!(
                    "“{}” of the device {id} takes {} from {} to {}.",
                    info.key,
                    if info.flags.stepped {
                        "whole numbers"
                    } else {
                        "values"
                    },
                    info.min,
                    info.max
                ))
            },
        )
    }
}

impl Params {
    fn stored(
        &self,
        values: &BTreeMap<String, f64>,
        unknown: &dyn Fn(&str) -> AgentError,
        out_of_range: &dyn Fn(&ParamInfo) -> AgentError,
    ) -> Result<BTreeMap<String, f32>, AgentError> {
        values
            .iter()
            .map(|(id, &value)| {
                let info = self
                    .infos
                    .iter()
                    .find(|info| info.key == *id)
                    .ok_or_else(|| unknown(id))?;
                if info.flags.read_only {
                    return Err(invalid(format!(
                        "The device parameter “{id}” is read-only."
                    )));
                }
                let stored = box_value(info, value, self.hosted) as f32;
                if !info.min.is_finite()
                    || !info.max.is_finite()
                    || !(info.min..=info.max).contains(&value)
                    || (info.flags.stepped && value.fract() != 0.0)
                    || !stored.is_finite()
                {
                    return Err(out_of_range(info));
                }
                Ok((id.clone(), stored))
            })
            .collect()
    }
}

/// What a device box asks for.
pub(super) fn type_of(project: &Project, device: Uuid) -> Option<TypeRef> {
    let b = project.graph().get_box(device)?;
    Some(if plugin::is_hosted(b) {
        TypeRef::Hosted(PluginRef::of(b)?)
    } else {
        TypeRef::Native(b.get(key::DEVICE_ID).to_text())
    })
}

pub(super) fn chosen_type(choice: &PluginMenuChoice) -> TypeRef {
    match choice {
        PluginMenuChoice::AddDevice(device) => TypeRef::Native(device.id.clone()),
        PluginMenuChoice::AddPlugin(plugin) | PluginMenuChoice::InstrumentOnNewTrack(plugin) => {
            TypeRef::Hosted(plugin.plugin.clone())
        }
    }
}

/// Every type `insert_device` takes, or the named ones with a built-in's parameters. The whole list
/// leaves them out: fifty devices have over 1,300, more than a client reads in one reply.
pub fn device_types(
    context: &mut DeviceContext<'_>,
    ids: Option<&[String]>,
) -> Result<Vec<DeviceType>, AgentError> {
    let menu = context.menu;
    let every = || {
        let built_in = menu.built_in.iter().cloned();
        built_in
            .map(PluginMenuChoice::AddDevice)
            .chain(menu.hosted.iter().cloned().map(PluginMenuChoice::AddPlugin))
            .collect()
    };
    let choices: Vec<_> = match ids {
        Some(ids) => ids
            .iter()
            .map(|id| context.choice(id))
            .collect::<Result<_, _>>()?,
        None => every(),
    };
    choices
        .iter()
        .map(|choice| {
            Ok(match choice {
                PluginMenuChoice::AddDevice(device) => DeviceType {
                    device_type_id: device.id.clone(),
                    name: device.name.clone(),
                    category: device.category.clone(),
                    plugin_format: None,
                    parameters: match ids {
                        Some(_) => Some(parameter_types(context.fresh(&chosen_type(choice))?)),
                        None => None,
                    },
                },
                PluginMenuChoice::AddPlugin(plugin)
                | PluginMenuChoice::InstrumentOnNewTrack(plugin) => DeviceType {
                    device_type_id: plugin.plugin.key(),
                    name: plugin.plugin.name.clone(),
                    category: if plugin.instrument {
                        "Instrument"
                    } else {
                        "Effect"
                    }
                    .into(),
                    plugin_format: Some(plugin.format.clone()),
                    parameters: None,
                },
            })
        })
        .collect()
}

fn parameter_types(instance: &dyn PluginInstance) -> Vec<ParameterType> {
    instance
        .params()
        .iter()
        .filter(|info| !info.flags.read_only)
        .map(|info| ParameterType {
            id: info.key.clone(),
            name: info.name.clone(),
            min: info.min,
            max: info.max,
            default: info.default,
            display: display(instance, info),
        })
        .collect()
}

/// How a parameter's values read, off the text the device itself shows for them.
pub(super) fn display(instance: &dyn PluginInstance, info: &ParamInfo) -> ParameterDisplay {
    let text = |value: f64| instance.format_param(info.id, value);
    let mut display = ParameterDisplay {
        unit: unit(info, &text),
        stepped: info.flags.stepped,
        choices: Vec::new(),
    };
    let span = info.max - info.min;
    if display.unit.is_none() && info.flags.stepped && (1.0..=MAX_CHOICES).contains(&span) {
        let choices: Vec<_> = (0..=span as u32)
            .map(|step| {
                let value = info.min + f64::from(step);
                Choice {
                    value,
                    name: text(value).trim().to_owned(),
                }
            })
            .collect();
        // Names that only repeat the numbers say nothing.
        if choices
            .iter()
            .any(|choice| choice.name.parse::<f64>().ok() != Some(choice.value))
        {
            display.choices = choices;
        }
    }
    display
}

/// The unit after the number, when the text shows the parameter's own value in one unit over the
/// whole range. A device that shows 0.5 as "50 %", or changes from Hz to kHz, has none to give: the
/// value a call sends would be read in the wrong one.
fn unit(info: &ParamInfo, text: &dyn Fn(f64) -> String) -> Option<String> {
    let mut unit: Option<String> = None;
    for value in [info.min, info.default, info.max] {
        let text = text(value);
        let text = text.trim();
        let end = text
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | '−')))
            .unwrap_or(text.len());
        let (number, rest) = if let Some(rest) = text.strip_prefix("-inf") {
            (None, rest)
        } else {
            (Some(&text[..end]), &text[end..])
        };
        if let Some(number) = number {
            let shown: f64 = number.replace('−', "-").parse().ok()?;
            let decimals = number.split_once('.').map_or(0, |(_, d)| d.len());
            let rounding = 0.51 * 10f64.powi(-(decimals as i32));
            if (shown - value).abs() > rounding {
                return None;
            }
        }
        let rest = rest.trim();
        if rest.is_empty() || unit.as_deref().is_some_and(|unit| unit != rest) {
            return None;
        }
        unit = Some(rest.to_owned());
    }
    unit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_is_given_only_where_the_text_shows_the_value_itself() {
        let info = |min, max, default| ParamInfo {
            id: zonus_plugin_api::ParamId(0),
            key: String::new(),
            name: String::new(),
            module: String::new(),
            min,
            max,
            default,
            flags: Default::default(),
        };
        let level = info(-60.0, 12.0, 0.0);
        let decibels = |v: f64| format!("{v:.1} dB");
        assert_eq!(unit(&level, &decibels).as_deref(), Some("dB"));
        let silent = |v: f64| {
            if v <= -60.0 {
                "-inf dB".into()
            } else {
                decibels(v)
            }
        };
        assert_eq!(unit(&level, &silent).as_deref(), Some("dB"));
        let ratio = info(0.0, 1.0, 0.5);
        assert_eq!(unit(&ratio, &|v| format!("{:.0} %", v * 100.0)), None);
        assert_eq!(unit(&ratio, &|v| format!("{v:.2}")), None);
        let hertz = |v: f64| {
            if v < 1000.0 {
                format!("{v:.0} Hz")
            } else {
                format!("{:.1} kHz", v / 1000.0)
            }
        };
        assert_eq!(unit(&info(20.0, 20_000.0, 440.0), &hertz), None);
    }
}
