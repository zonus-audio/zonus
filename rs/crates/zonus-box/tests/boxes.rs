//! Every integration test of zonus-box, as ONE binary: each file a module, the shared
//! fixtures at the root. Cargo links a binary per file otherwise -- each against the whole
//! dependency tree -- and macOS assesses every new binary at its first launch (about 10 s
//! each, measured by lane A), which a rebuild pays for every one of them.
//! Run one file's tests with: cargo test -p zonus-box --test boxes <file>::

mod box_graph;
mod history_file;
mod json_text;
mod values;
