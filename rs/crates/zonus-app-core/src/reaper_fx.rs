//! A REAPER FX chain's plug-ins found among this machine's (the person's call of 2026-10-24: import
//! the chains, the plug-ins that are here loaded, the rest as placeholders, without their settings
//! for now). Each format names its plug-in exactly in the `.RPP`, so nothing here guesses: a VST3
//! by its class id, an AU by its type, subtype and manufacturer codes, a CLAP by its id, an LV2 by
//! its URI, a JSFX by its path under an `Effects` folder. A VST2 is never hostable here,
//! and neither is one of Logic's own.

use zonus_model::import::session::{FxFormat, ImportedFx};
use zonus_plugin_api::{Format, PluginDescriptor};

/// Whether `path` is the JSFX `rel` names ("analysis/loudness_meter"): it ends with
/// `Effects/<rel>`, whichever separator either uses.
fn is_effect(path: &std::path::Path, rel: &str) -> bool {
    let path = path.to_string_lossy().replace('\\', "/");
    let rel = rel.replace('\\', "/");
    !rel.is_empty() && path.ends_with(&format!("Effects/{rel}"))
}

/// The plug-in among `known` (what a scan found) that `fx` names, if this machine has it.
pub fn find<'a>(fx: &ImportedFx, known: &'a [PluginDescriptor]) -> Option<&'a PluginDescriptor> {
    let format = match fx.format {
        FxFormat::Vst3 => Format::Vst3,
        FxFormat::Au => Format::Au,
        FxFormat::Clap => Format::Clap,
        FxFormat::Lv2 => Format::Lv2,
        FxFormat::Js => Format::Jsfx,
        FxFormat::Vst2 | FxFormat::Logic => return None,
    };
    known
        .iter()
        .filter(|d| d.format == format)
        .find(|d| match fx.format {
            // The class id as hex: case is not part of it.
            FxFormat::Vst3 => d.id.eq_ignore_ascii_case(&fx.key),
            FxFormat::Js => is_effect(&d.path, &fx.key),
            _ => d.id == fx.key,
        })
}
