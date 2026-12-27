//! The document's plug-in references and device states as the host's own types, and back: the model
//! names no plug-in format, and the host knows no document.

use zonus_model::plugin::{DeviceState, PluginRef};
use zonus_plugin_api as api;

/// What a project keeps of a plug-in of the host's.
pub fn stored_ref(plugin: &api::PluginRef) -> PluginRef {
    PluginRef {
        format: plugin.format.name().into(),
        id: plugin.id.clone(),
        name: plugin.name.clone(),
        vendor: plugin.vendor.clone(),
        version: plugin.version.clone(),
    }
}

/// The same of a plug-in a scan found.
pub fn stored_ref_of(found: &api::PluginDescriptor) -> PluginRef {
    stored_ref(&api::PluginRef::from(found))
}

/// The reference as the host resolves it; an error for a format no host here opens (a plug-in an
/// import did not find on this machine, or a newer project's).
pub fn host_ref(plugin: &PluginRef) -> api::PluginResult<api::PluginRef> {
    let format = api::Format::from_name(&plugin.format).ok_or_else(|| {
        api::PluginError::NotFound(format!(
            "{} ({}) is not on this machine",
            plugin.display_name(),
            plugin.format
        ))
    })?;
    Ok(api::PluginRef {
        format,
        id: plugin.id.clone(),
        name: plugin.name.clone(),
        vendor: plugin.vendor.clone(),
        version: plugin.version.clone(),
    })
}

pub fn stored_state(state: &api::PluginState) -> DeviceState {
    state.iter().collect()
}

pub fn host_state(state: &DeviceState) -> api::PluginState {
    state.iter().collect()
}
