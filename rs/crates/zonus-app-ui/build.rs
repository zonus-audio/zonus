//! The bundled toolbar icons, embedded: every SVG in `resources/icons/lucide` (Lucide, ISC, with
//! its licence beside it) and `resources/icons/zonus` (ours, in the same style), by file name --
//! the "svg:<name>" keys resolve by name, so names are unique across both, as in the C++ build.

use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/icons");
    let mut rows = Vec::new();
    for dir in ["lucide", "zonus"] {
        let d = root.join(dir);
        println!("cargo:rerun-if-changed={}", d.display());
        let mut files: Vec<_> = std::fs::read_dir(&d)
            .unwrap_or_else(|e| panic!("{}: {e}", d.display()))
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "svg"))
            .collect();
        files.sort();
        for f in files {
            let name = f.file_stem().unwrap().to_string_lossy().to_string();
            let path = f.canonicalize().unwrap();
            rows.push(format!(
                "    ({name:?}, include_bytes!({:?})),",
                path.display().to_string()
            ));
        }
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("icons.rs");
    let text = format!(
        "/// Every bundled icon: its name and its SVG.\npub static BUNDLED: &[(&str, &[u8])] = &[\n{}\n];\n",
        rows.join("\n")
    );
    std::fs::write(out, text).unwrap();
}
