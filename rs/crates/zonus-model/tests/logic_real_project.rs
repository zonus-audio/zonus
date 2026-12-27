//! The Logic reader over a real project, which is private and not in the repository:
//! `ZONUS_TEST_LOGIC_PROJECT=<a .logicx> cargo test -p zonus-model logic_real -- --ignored --nocapture`
//! prints what it holds, for comparing with Logic by eye, and checks what must hold of any.

use zonus_model::import::logic;
use zonus_model::import::session::ImportedSession;
use zonus_model::import::session_import::to_graph_importing_fx;

fn print(s: &ImportedSession) {
    println!(
        "{} at {} Hz, master {:.3} {:?}",
        s.name,
        s.sample_rate,
        s.master_gain,
        s.master_fx.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    println!("tempo {:?}", s.tempo_points);
    println!("meter {:?}", s.meter_points);
    for m in &s.markers {
        println!("marker {:.3} {}", m.start, m.name);
    }
    for (i, t) in s.tracks.iter().enumerate() {
        println!(
            "{i:3} ^{:3} {:28} {:08x} gain {:.3} pan {:+.2}{}{}{} | {} clips {} folders {} midi | fx {} | env {:?} | sends {:?}",
            t.parent,
            t.name,
            t.colour,
            t.gain,
            t.pan,
            if t.muted { " M" } else { "" },
            if t.soloed { " S" } else { "" },
            if t.master_send { "" } else { " no-master" },
            t.clips.len(),
            t.take_folders.len(),
            t.midi_clips.len(),
            t.fx.len(),
            t.envelopes
                .iter()
                .map(|e| (e.key.as_str(), e.points.len()))
                .collect::<Vec<_>>(),
            t.sends
                .iter()
                .map(|x| (x.target_track, (x.gain * 1000.0).round() / 1000.0, x.tap))
                .collect::<Vec<_>>(),
        );
    }
    for line in &s.report {
        println!("- {line}");
    }
}

#[test]
#[ignore = "needs ZONUS_TEST_LOGIC_PROJECT"]
fn logic_real_project_reads_whole() {
    let Some(path) = std::env::var_os("ZONUS_TEST_LOGIC_PROJECT") else {
        return;
    };
    let s = logic::read_file(std::path::Path::new(&path)).expect("a Logic project");
    print(&s);
    let clips = s.tracks.iter().flat_map(|t| {
        t.clips
            .iter()
            .chain(t.take_folders.iter().flat_map(|f| &f.takes))
    });
    for c in clips {
        assert!(
            std::path::Path::new(&c.source_file).is_file(),
            "{} is on disk",
            c.source_file
        );
        assert!(
            c.position >= 0.0 && c.length > 0.0 && c.offset >= 0.0,
            "{c:?}"
        );
    }
    for f in s.tracks.iter().flat_map(|t| &t.take_folders) {
        for v in &f.comp.variants {
            for w in v.segments.windows(2) {
                assert!((w[0].end - w[1].start).abs() < 1.0e-9, "{w:?}");
            }
        }
    }
    let build = to_graph_importing_fx(&s, 48000.0, &|_| None);
    println!("{} files, {} takes", build.media.len(), build.takes.len());
    for line in &build.report {
        println!("= {line}");
    }
}
