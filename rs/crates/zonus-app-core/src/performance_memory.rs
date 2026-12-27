//! The performance panel's memory: the process as the OS
//! counts it, what Zonus's own parts hold as their owners count it, and the rest -- plug-ins,
//! libraries, the GPU driver's share -- as one row, honestly labelled. Nothing is attributed to a
//! single plug-in: a hosted plug-in allocates from the process's own heap and nothing in the
//! process can tell its bytes apart (the person's decision, 2026-10-26).

use zonus_engine::live_perf::MemoryFacts;
use zonus_engine::perf::ProcessMemory;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryRow {
    pub part: String,
    pub size: String,
    pub detail: String,
}

/// "12.3 MB" (decimal megabytes, as Activity Monitor and Finder count them).
pub fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1.0e6;
    if mb >= 1000.0 {
        format!("{:.2} GB", mb / 1000.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

/// The rows for the process `process` (none where the OS does not say), the engine's `facts` and
/// the undo history's steps.
pub fn memory_rows(
    process: Option<ProcessMemory>,
    facts: &MemoryFacts,
    history: (usize, usize),
) -> Vec<MemoryRow> {
    let row = |part: &str, size: u64, detail: String| MemoryRow {
        part: part.to_string(),
        size: megabytes(size),
        detail,
    };
    let m = &facts.media;
    let counted = m.ram_bytes
        + m.streamed_bytes
        + facts.stretch_bytes
        + facts.engine_bytes
        + facts.frozen_bytes;
    let mut rows = Vec::new();
    if let Some(p) = process {
        rows.push(row(
            "Zonus in all",
            p.footprint,
            format!(
                "as the system counts it; {} resident, {} at most so far",
                megabytes(p.resident),
                megabytes(p.peak)
            ),
        ));
    }
    rows.push(row(
        "Audio in memory",
        m.ram_bytes,
        format!("{} file(s) read whole", m.ram_files),
    ));
    rows.push(row(
        "Streamed audio",
        m.streamed_bytes,
        format!("{} file(s), the windows read ahead", m.streamed_files),
    ));
    rows.push(row(
        "Stretch renders",
        facts.stretch_bytes,
        format!("{} clip(s) rendered at their tempo", facts.stretch_renders),
    ));
    if facts.frozen_tracks > 0 {
        rows.push(row(
            "Frozen tracks",
            facts.frozen_bytes,
            format!("{} track(s) played from their capture", facts.frozen_tracks),
        ));
    }
    rows.push(row(
        "Engine buffers",
        facts.engine_bytes,
        "the tracks', their plug-ins' and the block's".to_string(),
    ));
    rows.push(MemoryRow {
        part: "Undo history".into(),
        size: String::new(),
        detail: format!(
            "{} step(s) to undo, {} to redo; not counted above",
            history.0, history.1
        ),
    });
    if let Some(p) = process {
        rows.push(row(
            "The rest",
            p.footprint.saturating_sub(counted),
            "plug-ins, libraries, the interface and the GPU driver's share: the system does not \
             tell them apart, so no plug-in is given a figure of its own"
                .to_string(),
        ));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_engine::runtime_clips::MediaMemory;

    #[test]
    fn the_rest_is_what_the_system_counts_less_what_zonus_counts() {
        let facts = MemoryFacts {
            media: MediaMemory {
                ram_files: 2,
                ram_bytes: 40_000_000,
                streamed_files: 3,
                streamed_bytes: 6_000_000,
            },
            stretch_renders: 1,
            stretch_bytes: 4_000_000,
            engine_bytes: 2_500_000,
            frozen_tracks: 0,
            frozen_bytes: 0,
        };
        let process = ProcessMemory {
            footprint: 300_000_000,
            resident: 280_000_000,
            peak: 320_000_000,
        };
        let rows = memory_rows(Some(process), &facts, (12, 1));
        let get = |p: &str| rows.iter().find(|r| r.part == p).unwrap().clone();
        assert_eq!(get("Zonus in all").size, "300 MB");
        assert_eq!(get("Audio in memory").size, "40 MB");
        assert_eq!(get("Engine buffers").size, "2.5 MB");
        assert_eq!(get("The rest").size, "248 MB", "300 - 40 - 6 - 4 - 2.5");
        assert!(get("Undo history").detail.starts_with("12 step(s) to undo"));
        assert!(
            rows.iter().all(|r| r.part != "Frozen tracks"),
            "no frozen track, no row"
        );
        assert!(
            memory_rows(None, &facts, (0, 0))
                .iter()
                .all(|r| r.part != "The rest" && r.part != "Zonus in all"),
            "without the system's figure there is no rest to show"
        );
    }

    #[test]
    fn megabytes_as_the_system_counts_them() {
        assert_eq!(megabytes(1_234_567), "1.2 MB");
        assert_eq!(megabytes(123_456_789), "123 MB");
        assert_eq!(megabytes(2_345_678_901), "2.35 GB");
    }
}
