//! A REAPER FX chain's plug-ins (`<FXCHAIN>` and `<MASTERFXLIST>`):
//! which plug-in each entry is, as a scan knows it, whether it was bypassed, and its chunk
//! kept whole. Its settings are not read: they are the plug-in's own blob, and phase 1 imports the
//! plug-ins at their defaults.
//!
//! An entry is a chunk preceded by its `BYPASS bypassed offline …` line:
//! - `<VST "VST3: Name (Vendor)" file 0 "" 285855749{2046…0000} ""` -- VST3: the class id between
//!   the braces; `<VST "VST: Name" file 0 "" 1919247729<5653…> ""` -- VST2: the file;
//! - `<AU "AUi: Name" "Vendor: Name" "" type subtype manufacturer` -- the three four-character codes;
//! - `<JS path ""` -- the path below the Effects folder;
//! - `<CLAP "CLAP: Name" id …` and `<LV2 "LV2: Name" uri …` -- the id or URI after the name (no
//!   session here has either: the layout is REAPER's documented one, not seen).

use super::super::rpp::Node;
use super::super::session::{FxFormat, ImportedFx};

/// Every plug-in of a chain, in order.
pub(super) fn read_chain(chain: &Node) -> Vec<ImportedFx> {
    let mut out = Vec::new();
    let mut bypassed = false;
    for c in &chain.children {
        if !c.is_chunk {
            if c.name == "BYPASS" {
                bypassed = c.flag(0, false) || c.flag(1, false);
            }
            continue;
        }
        if let Some(fx) = read_entry(c, bypassed) {
            out.push(fx);
        }
        bypassed = false;
    }
    out
}

fn read_entry(fx: &Node, bypassed: bool) -> Option<ImportedFx> {
    let (format, name, key) = match fx.name.as_str() {
        "VST" => {
            let name = fx.text_or(0, "");
            let id = fx.text_or(4, "");
            match (id.find('{'), id.find('}')) {
                (Some(a), Some(b)) if b > a => (FxFormat::Vst3, name, id[a + 1..b].to_string()),
                _ => (FxFormat::Vst2, name, fx.text_or(1, "")),
            }
        }
        "AU" => {
            let code = |i| four_cc(fx.integer(i, 0));
            let key = format!("{},{},{}", code(3), code(4), code(5));
            (FxFormat::Au, fx.text_or(0, ""), key)
        }
        "CLAP" => (FxFormat::Clap, fx.text_or(0, ""), fx.text_or(1, "")),
        "LV2" => (FxFormat::Lv2, fx.text_or(0, ""), fx.text_or(1, "")),
        "JS" => {
            let path = fx.text_or(0, "");
            (FxFormat::Js, format!("JS: {path}"), path)
        }
        _ => return None,
    };
    let display_name = match name.split_once(": ") {
        Some((prefix, rest)) if !prefix.contains(' ') => rest.to_string(),
        _ => name.clone(),
    };
    Some(ImportedFx {
        format,
        name,
        display_name,
        key,
        bypassed,
        chunk: chunk_text(fx, 0),
    })
}

/// An AU code as its four characters, as the AU host spells the component ("aumu").
fn four_cc(code: i32) -> String {
    (code as u32)
        .to_be_bytes()
        .iter()
        .map(|b| char::from(*b))
        .collect()
}

/// A chunk back as text, a line per node, nested two spaces deeper. The values were unquoted by the
/// parser; one that is empty or holds a space is quoted again, as REAPER writes it.
fn chunk_text(node: &Node, depth: usize) -> String {
    let indent = "  ".repeat(depth);
    let mut line = format!(
        "{indent}{}{}",
        if node.is_chunk { "<" } else { "" },
        node.name
    );
    for v in &node.values {
        line.push(' ');
        if v.is_empty() || v.contains(' ') {
            line.push('"');
            line.push_str(v);
            line.push('"');
        } else {
            line.push_str(v);
        }
    }
    if !node.is_chunk {
        return line;
    }
    let mut out = vec![line];
    out.extend(node.children.iter().map(|c| chunk_text(c, depth + 1)));
    out.push(format!("{indent}>"));
    out.join("\n")
}
