//! The crate dependency rule, checked against `cargo metadata`.
//!
//! Only edges between Zonus crates are checked; third-party dependencies are `cargo deny`'s job.
//! A failure names every forbidden edge, so the fix is obvious from the message alone.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// For each workspace crate: the Zonus crates it may depend on directly. `None` means anything
/// (the binary, which wires everything together, and the tools).
fn allowed() -> BTreeMap<&'static str, Option<&'static [&'static str]>> {
    BTreeMap::from([
        ("zonus-agent-protocol", Some(&[][..])),
        ("zonus-mcp", Some(&["zonus-agent-protocol"][..])),
        ("zonus-box", Some(&[][..])),
        ("zonus-model", Some(&["zonus-box", "zonus-media"][..])),
        (
            "zonus-engine",
            Some(
                &[
                    "zonus-box",
                    "zonus-model",
                    "zonus-media",
                    // The offline renderer streams a WAV; zonus-wav is the leaf writer zonus-media
                    // itself uses.
                    "zonus-wav",
                    // The master's BS.1770 meter: the DSP the app and the devices share, a leaf
                    // crate of zonus-device-sdk (C++ `sdk/dsp`).
                    "zonus-dsp",
                    "zonus-io-api",
                    "zonus-plugin-api",
                ][..],
            ),
        ),
        (
            "zonus-app-core",
            Some(
                &[
                    "zonus-agent-protocol",
                    "zonus-box",
                    "zonus-model",
                    "zonus-engine",
                    "zonus-media",
                    // The agent's offline analysis report reads the same BS.1770 meter as the
                    // engine's master meters.
                    "zonus-dsp",
                    "zonus-io-api",
                    "zonus-plugin-api",
                ][..],
            ),
        ),
        // The app's device factory (Rust bundle, then C++, plus hosted plug-ins), shared by the
        // app and the oracle. It is the hosting layer's consumer, so it lives outside app-core,
        // which must not depend on hosting.
        (
            "zonus-device-chain",
            Some(&["zonus-plugin-api", "zonus-plugin-host"][..]),
        ),
        ("zonus-app-ui", Some(&["zonus-app-core", "zonus-ui"][..])),
        ("zonus", None),
        ("oracle", None),
        ("checks", None),
    ])
}

fn is_ours(name: &str) -> bool {
    name.starts_with("zonus")
}

#[test]
fn every_dependency_between_zonus_crates_is_allowed() {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .expect("run cargo metadata");
    assert!(
        out.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).expect("metadata JSON");

    let rules = allowed();
    let members: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().unwrap())
        .collect();
    let mut seen = BTreeSet::new();
    let mut violations = Vec::new();
    // Path dependencies outside the workspace (the libraries under .deps/) are listed too; only
    // the members are subject to this rule.
    for pkg in meta["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .filter(|p| members.contains(p["id"].as_str().unwrap()))
    {
        let name = pkg["name"].as_str().unwrap();
        seen.insert(name.to_string());
        let rule = rules.get(name).unwrap_or_else(|| {
            panic!("workspace crate {name} has no entry in the dependency rule; add one")
        });
        for dep in pkg["dependencies"].as_array().unwrap() {
            let dep_name = dep["name"].as_str().unwrap();
            let dev = dep["kind"].as_str() == Some("dev");
            if dep_name == "zonus-mcp" {
                violations.push(format!("{name} -> {dep_name} (standalone binary)"));
            } else if let Some(allowed) = rule
                && is_ours(dep_name)
                && (!dev || matches!(name, "zonus-agent-protocol" | "zonus-mcp"))
                && !allowed.contains(&dep_name)
            {
                violations.push(format!("{name} -> {dep_name} (allowed: {allowed:?})"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "forbidden dependencies:\n  {}",
        violations.join("\n  ")
    );

    let missing: Vec<_> = rules.keys().filter(|k| !seen.contains(**k)).collect();
    assert!(
        missing.is_empty(),
        "the rule names crates the workspace no longer has: {missing:?}"
    );
}
