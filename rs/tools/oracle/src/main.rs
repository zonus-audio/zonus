//! The oracle: what the app makes of the projects, scripts and imports of a private corpus, against the
//! answers recorded for them (`recorded.rs`), and the tools to look at a difference by hand.
//!
//! ```text
//! oracle dump-graph <project> <out.json>        (ZONUS_DUMP_HISTORY=full adds the log)
//! oracle resave <project> <out.zproj|out.zonus>
//! oracle run-script <ops.json> <out.json>      (ZONUS_DUMP_HISTORY=full adds the log)
//! oracle compare-ops <a.json> <b.json>
//! oracle compare-graph <a.json> <b.json>
//! oracle render <project> <out.wav>             (ZONUS_RENDER_START/_END/_RATE)
//! oracle compare-wav <a.wav> <b.wav> [--floor-dbfs -120]
//! ```
//!
//! Every comparison prints the numbers it compared, pass or fail, and exits non-zero on a failure,
//! so a corpus run is a shell loop and its log is the report.

mod canonical;
mod devices;
mod dump;
mod graph;
#[cfg(test)]
mod ir_project;
#[cfg(test)]
mod live;
mod midi_files;
mod reaper_session;
#[cfg(test)]
mod recorded;
mod render;
#[cfg(test)]
mod render_threads;
mod script;
mod session;
mod wav;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("dump-graph") if args.len() == 3 => dump::dump_to_file(&args[1], &args[2]),
        Some("run-script") if args.len() == 3 => script::run_to_file(&args[1], &args[2]),
        Some("compare-ops") if args.len() == 3 => canonical::compare_files(&args[1], &args[2]),
        Some("resave") if args.len() == 3 => dump::resave(&args[1], &args[2]),
        Some("compare-graph") if args.len() == 3 => graph::compare_files(&args[1], &args[2]),
        Some("reaper-session") if args.len() == 3 => reaper_session::write_file(&args[1], &args[2]),
        Some("midi-song") if args.len() == 3 => midi_files::write_file(&args[1], &args[2]),
        Some("render") if args.len() == 3 => render::render_to(&args[1], &args[2]),
        Some("compare-wav") if args.len() >= 3 => {
            let floor = match args.iter().position(|a| a == "--floor-dbfs") {
                Some(i) => match args.get(i + 1).and_then(|v| v.parse::<f64>().ok()) {
                    Some(f) => f,
                    None => return usage("--floor-dbfs needs a number"),
                },
                None => -120.0,
            };
            wav::compare_files(&args[1], &args[2], floor)
        }
        _ => return usage("unknown command"),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("oracle: {e}");
            ExitCode::from(2)
        }
    }
}

fn usage(why: &str) -> ExitCode {
    eprintln!(
        "oracle: {why}\nusage:\n  oracle dump-graph <project> <out.json>\n  oracle run-script <ops.json> <out.json>\n  oracle compare-ops <a.json> <b.json>\n  oracle resave <project> <out.zproj|out.zonus>\n  oracle compare-graph <a.json> <b.json>\n  oracle reaper-session <project.RPP> <out.json>\n  oracle midi-song <file.mid> <out.json>\n  oracle render <project> <out.wav>\n  oracle compare-wav <a.wav> <b.wav> [--floor-dbfs -120]"
    );
    ExitCode::from(2)
}
