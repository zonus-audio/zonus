//! A plug-in with no editor of its own, shown as its parameters: a row per parameter that a
//! person can move -- hidden and read-only ones left out -- with its range, its value and the plug-in's own text for it.

use zonus_plugin_api::ParamInfo;

#[derive(Clone, Debug, PartialEq)]
pub struct ParamRow {
    /// What the box keeps it under (`ParamInfo::key`).
    pub key: String,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub value: f64,
    /// The plug-in's text for the value ("-6.0 dB").
    pub text: String,
    pub stepped: bool,
}

/// The rows of `params`, with each one's value and text as the running plug-in answers.
pub fn param_rows(
    params: &[ParamInfo],
    value: &dyn Fn(&ParamInfo) -> Option<f64>,
    text: &dyn Fn(&ParamInfo, f64) -> String,
) -> Vec<ParamRow> {
    params
        .iter()
        .filter(|p| !p.flags.hidden && !p.flags.read_only && !p.flags.bypass)
        .map(|p| {
            let v = value(p).unwrap_or(p.default);
            let name = if p.name.trim().is_empty() {
                p.key.clone()
            } else {
                p.name.clone()
            };
            ParamRow {
                key: p.key.clone(),
                name,
                min: p.min.min(p.max),
                max: p.max.max(p.min),
                value: v,
                text: text(p, v),
                stepped: p.flags.stepped,
            }
        })
        .collect()
}
