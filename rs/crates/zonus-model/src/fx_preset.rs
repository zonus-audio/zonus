//! An FX-chain preset as a value (`model/FxPreset`): a track's whole FX, written by
//! `Project::fx_chain_to_value` and applied by `apply_fx_chain` / `append_fx_chain`: every FX tree,
//! hosted plug-ins and the chain bypass. (Reading and writing the files is the presets' work.)

use zonus_box::{Object, Value};

use crate::fx_tree::{Kind, Node};

pub const FORMAT: &str = "zonus-fx-chain";
pub const VERSION: i32 = 3;

/// One FX tree of a chain.
#[derive(Clone, Debug)]
pub struct ChainTree {
    pub tap: i32,
    pub ret: i32,
    pub enabled: bool,
    pub wet: f64,
    /// The layout with index leaves (`tree_to_value`'s shape).
    pub tree: Value,
    /// The device entries.
    pub devices: Value,
}

impl Default for ChainTree {
    fn default() -> Self {
        Self {
            tap: 0,
            ret: 0,
            enabled: true,
            wet: 1.0,
            tree: Value::Void,
            devices: Value::Void,
        }
    }
}

/// The layout with each leaf's device index as `d` (a chain names no box ids).
pub fn tree_to_value(n: &Node) -> Value {
    let o = Object::new().with("k", n.kind as i32);
    if n.is_device() {
        o.with("d", n.device).into()
    } else {
        o.with("c", n.children.iter().map(tree_to_value).collect::<Value>())
            .into()
    }
}

/// The inverse; a missing `k` is serial, a missing `d` -1.
pub fn tree_from_value(v: &Value) -> Node {
    let k = v
        .as_object()
        .and_then(|o| o.get("k"))
        .map_or(Kind::Serial as i32, Value::to_int);
    let kind = match k {
        0 => Kind::Device,
        2 => Kind::Parallel,
        _ => Kind::Serial,
    };
    let mut n = Node {
        kind,
        device: -1,
        children: Vec::new(),
    };
    if kind == Kind::Device {
        n.device = v
            .as_object()
            .and_then(|o| o.get("d"))
            .map_or(-1, Value::to_int);
    } else if let Some(arr) = v.get("c").as_array() {
        n.children = arr.iter().map(tree_from_value).collect();
    }
    n
}

pub fn is_chain(v: &Value) -> bool {
    crate::preset_file::is_format(v, FORMAT, VERSION)
}

/// Why `v` is refused, when it is a chain of another version.
pub fn refusal(v: &Value) -> Option<String> {
    let name = v.is_object().then(|| v.get("format").to_text())?;
    (name == FORMAT || name.starts_with("zonus-fxchain-"))
        .then(|| crate::preset_file::refused_version(v, "FX chain", VERSION))
        .flatten()
}

/// The chain's trees, in order.
pub fn trees_of(v: &Value) -> Vec<ChainTree> {
    let prop = |o: &Value, k: &str| o.as_object().and_then(|ob| ob.get(k)).cloned();
    v.as_object()
        .and_then(|o| o.get("trees"))
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .map(|t| ChainTree {
            tap: prop(t, "tap").map_or(0, |x| x.to_int()),
            ret: prop(t, "return").map_or(0, |x| x.to_int()),
            enabled: prop(t, "enabled").is_none_or(|x| x.to_bool()),
            wet: prop(t, "wet").map_or(1.0, |x| x.to_double()),
            tree: prop(t, "tree").unwrap_or_default(),
            devices: prop(t, "devices").unwrap_or_default(),
        })
        .collect()
}

// --- files (`FxPreset::readFile` and the rest) --------------------------------------------------

pub const FILE_EXTENSION: &str = ".fxchain";

pub fn name_of(v: &Value, file: Option<&std::path::Path>) -> String {
    crate::preset_file::name_of(v, file)
}

pub fn tags_of(v: &Value) -> Vec<String> {
    crate::preset_file::tags_of(v)
}

/// Void when the file is not a chain.
pub fn read_file(file: &std::path::Path) -> Value {
    crate::preset_file::read_file(file, is_chain, refusal)
}

pub fn write_file(file: &std::path::Path, chain: &Value) -> Result<(), String> {
    crate::preset_file::write_file(file, chain, is_chain, "an FX chain")
}

pub fn file_for(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    crate::preset_file::file_for(folder, name, FILE_EXTENSION)
}

pub fn rename_file(file: &std::path::Path, new_name: &str) -> Option<std::path::PathBuf> {
    crate::preset_file::rename_file(file, new_name, is_chain, refusal, FILE_EXTENSION)
}

/// `Zonus/FX Presets`, created on demand.
pub fn presets_dir() -> std::path::PathBuf {
    crate::preset_file::user_folder("FX Presets")
}
