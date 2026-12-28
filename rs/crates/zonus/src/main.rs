// A Windows app, not a console one: started from Explorer or a shortcut it opened a terminal window
// before its own (the user, 2026-12-20). From a terminal its output still goes there
// (`console::attach`).
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

//! The Zonus binary: the app (`zonus`, phase P6, the shell so far), and a command line:
//!
//! ```text
//! zonus [project]                               the app, with the project open
//! zonus snapshot <out.ppm> [WxH] [menu=N] [project=P] [zoom=Z]  the main window, headless, into a file
//! zonus devices                                  every audio device and MIDI port this OS offers
//! zonus play <project> [--driver NAME] [--device ID] [--seconds S] [--buffer F] [--threads N] [--ahead MS] [--perf] [--silent]
//! zonus icon <dir>                                the app icon: an iconset for `iconutil` (macOS),
//!                                                  zonus.ico (Windows), a hicolor icon theme folder (elsewhere)
//! ```
//!
//! `play` opens the device at its current rate and buffer size, opens the project (a `.zproj`
//! folder, or a `.zonus` archive) at that rate, and plays it to its end, or for
//! `--seconds`. Devices from plugins are silent until the CLAP host (phase P4) loads them.
//! `--driver` is a name of Audio Settings' driver list ("Wasapi exclusive"), the first when absent.
//! `--buffer`, `--threads` (0 Auto) and `--ahead` (render ahead, ms) set what Audio Settings sets;
//! `--perf` prints the engine's figures each second (xruns, the block against its deadline, the
//! tracks' phase, each thread's share) and `--silent` routes the master bus to no output.

mod agent_endpoint;
mod audio;
mod audio_silent;
mod console;
mod gui;
mod icon;
mod play;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use zonus_io_api::{AudioBackend, DeviceId};

#[derive(Debug, PartialEq)]
enum Command {
    /// The app's windows, with a project open when one is named.
    Gui {
        project: Option<PathBuf>,
    },
    /// The main window rendered headless into a file.
    Snapshot {
        out: String,
        size: Option<(f32, f32)>,
        menu: Option<usize>,
        project: Option<PathBuf>,
        zoom: Option<f64>,
    },
    Devices,
    Play {
        project: PathBuf,
        device: Option<DeviceId>,
        seconds: Option<f64>,
        options: play::PlayOptions,
    },
    /// The app icon written as an `.iconset` on macOS, a `hicolor` folder elsewhere
    /// (rs/scripts/build.sh makes the bundle's or the desktop entry's from it).
    Icon {
        dir: PathBuf,
    },
    Help,
}

fn parse(args: &[String]) -> Result<Command, String> {
    match args.first().map(String::as_str) {
        None => Ok(Command::Gui { project: None }),
        Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("snapshot") => {
            let out = args.get(1).cloned().ok_or("snapshot needs a file")?;
            let mut size = None;
            let mut menu = None;
            let mut project = None;
            let mut zoom = None;
            for a in &args[2..] {
                if let Some((w, h)) = a.split_once('x')
                    && let (Ok(w), Ok(h)) = (w.parse(), h.parse())
                {
                    size = Some((w, h));
                } else if let Some(m) = a.strip_prefix("menu=") {
                    menu = Some(
                        m.parse()
                            .map_err(|_| format!("menu={m:?} is not a number"))?,
                    );
                } else if let Some(p) = a.strip_prefix("project=") {
                    project = Some(PathBuf::from(p));
                } else if let Some(z) = a.strip_prefix("zoom=") {
                    zoom = Some(
                        z.parse()
                            .map_err(|_| format!("zoom={z:?} is not a number"))?,
                    );
                } else {
                    return Err(format!("unexpected {a:?}"));
                }
            }
            Ok(Command::Snapshot {
                out,
                size,
                menu,
                project,
                zoom,
            })
        }
        Some("devices") => Ok(Command::Devices),
        Some("icon") => match &args[1..] {
            [dir] => Ok(Command::Icon { dir: dir.into() }),
            _ => Err("icon needs one directory".into()),
        },
        Some("play") => {
            let mut project = None;
            let mut device = None;
            let mut seconds = None;
            let mut options = play::PlayOptions::default();
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                let mut value = |flag: &str| {
                    rest.next()
                        .cloned()
                        .ok_or_else(|| format!("{flag} needs a value"))
                };
                match a.as_str() {
                    "--driver" => options.driver = Some(value("--driver")?),
                    "--device" => device = Some(DeviceId(value("--device")?)),
                    "--seconds" => {
                        let v = value("--seconds")?;
                        seconds =
                            Some(v.parse::<f64>().ok().filter(|s| *s > 0.0).ok_or_else(|| {
                                format!("--seconds {v:?} is not a positive number")
                            })?);
                    }
                    "--buffer" => {
                        let v = value("--buffer")?;
                        options.buffer = Some(
                            v.parse::<u32>()
                                .ok()
                                .filter(|f| *f > 0)
                                .ok_or_else(|| format!("--buffer {v:?} is not a frame count"))?,
                        );
                    }
                    "--threads" => {
                        let v = value("--threads")?;
                        options.threads = Some(
                            v.parse::<i32>()
                                .ok()
                                .filter(|n| *n >= 0)
                                .ok_or_else(|| format!("--threads {v:?} is not a count"))?,
                        );
                    }
                    "--ahead" => {
                        let v = value("--ahead")?;
                        options.ahead_ms = Some(
                            v.parse::<i32>()
                                .ok()
                                .filter(|n| *n >= 0)
                                .ok_or_else(|| format!("--ahead {v:?} is not a number of ms"))?,
                        );
                    }
                    "--perf" => options.perf = true,
                    "--silent" => options.silent = true,
                    p if project.is_none() && !p.starts_with("--") => {
                        project = Some(PathBuf::from(p))
                    }
                    other => return Err(format!("unexpected {other:?}")),
                }
            }
            let project = project.ok_or("play needs a project")?;
            Ok(Command::Play {
                project,
                device,
                seconds,
                options,
            })
        }
        Some(p) if args.len() == 1 && std::path::Path::new(p).exists() => Ok(Command::Gui {
            project: Some(PathBuf::from(p)),
        }),
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

const HELP: &str = "zonus [project]       the app\nzonus snapshot <out.ppm> [WxH] [menu=N] [project=P] [zoom=Z]\nzonus devices\nzonus play <project> [--driver NAME] [--device ID] [--seconds S]\nzonus icon <dir>";

fn devices() {
    for backend in zonus_audio_io::backends() {
        println!("audio: {:?}", backend.kind());
        match backend.devices() {
            Ok(list) => {
                for d in list {
                    let names = |c: &[zonus_io_api::ChannelInfo]| {
                        c.iter()
                            .map(|c| c.name.clone().unwrap_or_else(|| "-".into()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    println!(
                        "  {:?} id {:?}{}{}\n    in  {} [{}]\n    out {} [{}]\n    rates {:?} (now {}), buffers {:?} (now {})",
                        d.name,
                        d.id.0,
                        if d.is_default_input {
                            ", default in"
                        } else {
                            ""
                        },
                        if d.is_default_output {
                            ", default out"
                        } else {
                            ""
                        },
                        d.inputs.len(),
                        names(&d.inputs),
                        d.outputs.len(),
                        names(&d.outputs),
                        d.sample_rates,
                        d.default_sample_rate,
                        d.buffer_sizes,
                        d.default_buffer_frames
                    );
                }
            }
            Err(e) => println!("  {e}"),
        }
    }
    for (i, backend) in zonus_midi_io::backends().into_iter().enumerate() {
        println!("MIDI backend {i}:");
        match backend.ports() {
            Ok(ports) => ports.iter().for_each(|p| {
                println!(
                    "  {:?} {:?} id {:?}{}",
                    p.direction,
                    p.name,
                    p.id.0,
                    if p.is_virtual { " (ours)" } else { "" }
                )
            }),
            Err(e) => println!("  {e}"),
        }
    }
}

fn play(
    project: PathBuf,
    device: Option<DeviceId>,
    seconds: Option<f64>,
    options: &play::PlayOptions,
) -> Result<(), String> {
    let backends = zonus_audio_io::backends();
    let names = || backends.iter().map(|b| gui::driver_name(b.as_ref()));
    let backend: &dyn AudioBackend = match &options.driver {
        Some(name) => names()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(|i| backends[i].as_ref())
            .ok_or_else(|| {
                let all = names().collect::<Vec<_>>().join(", ");
                format!("no audio driver {name:?} (there are: {all})")
            })?,
        None => backends
            .first()
            .map(|b| b.as_ref())
            .ok_or("no audio backend on this system")?,
    };
    let device = play::pick_device(backend, device.as_ref())?;
    let mut playback = play::Playback::start_with(backend, device, &project, options)?;
    let c = &playback.config;
    let rate = f64::from(c.sample_rate);
    println!(
        "{} on {:?} ({:?}): {} Hz, {} frames, outputs {:?}, reported latency out {} frames; content {:.2} s",
        project.display(),
        playback.device.name,
        backend.kind(),
        c.sample_rate,
        c.max_frames,
        c.output_channels,
        c.latency.output_frames,
        playback.end as f64 / rate
    );
    println!(
        "threads {}, render ahead {} ms{}",
        playback.render_threads(),
        options.ahead_ms.unwrap_or(0),
        if options.silent { ", silent" } else { "" }
    );
    let started = Instant::now();
    let limit = seconds.map(Duration::from_secs_f64);
    let mut tally = play::PerfTally::default();
    let mut tick = 0u32;
    if options.perf {
        let _ = playback.perf_snapshot(); // from here on: the load has settled into playing
    }
    loop {
        std::thread::sleep(Duration::from_millis(100));
        playback.collect();
        tick += 1;
        if options.perf && tick.is_multiple_of(10) {
            let line = tally.second(
                &playback.perf_snapshot(),
                playback.xruns(),
                playback.stream_misses(),
                |id| playback.track_name(id),
            );
            println!("{:6.1} s {line}", started.elapsed().as_secs_f64());
        }
        let done = match limit {
            Some(l) => started.elapsed() >= l,
            None => playback.finished(),
        };
        if done {
            break;
        }
    }
    println!("stopped at {:.2} s", playback.position() as f64 / rate);
    if options.perf {
        println!("{}", tally.summary());
    }
    Ok(())
}

fn main() -> ExitCode {
    console::attach();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The plug-in scan's child: one file loaded, its answer printed (`gui_plugins`), so a plug-in
    // that crashes takes this process and not the app.
    if args.first().map(String::as_str) == Some("--one") {
        return ExitCode::from(zonus_plugin_host::scan::child_main(&args[1..]).clamp(0, 255) as u8);
    }
    let result = match parse(&args) {
        Ok(Command::Help) => {
            println!("{HELP}");
            Ok(())
        }
        Ok(Command::Devices) => {
            devices();
            Ok(())
        }
        Ok(Command::Gui { project }) => gui::run(project.as_deref()),
        Ok(Command::Snapshot {
            out,
            size,
            menu,
            project,
            zoom,
        }) => gui::snapshot(
            &out,
            size.map(|(w, h)| zonus_ui::Size::new(w, h)),
            menu,
            project.as_deref(),
            zoom,
        ),
        Ok(Command::Play {
            project,
            device,
            seconds,
            options,
        }) => play(project, device, seconds, &options),
        Ok(Command::Icon { dir }) => icon::write_platform_icons(&dir),
        Err(e) => Err(format!("{e}\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zonus: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_command_line() {
        assert_eq!(parse(&args("devices")), Ok(Command::Devices));
        assert_eq!(parse(&[]), Ok(Command::Gui { project: None }));
        let here = env!("CARGO_MANIFEST_DIR");
        assert_eq!(
            parse(&[here.to_string()]),
            Ok(Command::Gui {
                project: Some(here.into())
            }),
            "a path that exists opens the app with it"
        );
        assert_eq!(parse(&args("help")), Ok(Command::Help));
        assert_eq!(
            parse(&args("snapshot s.ppm 800x500 menu=5 project=p.zproj")),
            Ok(Command::Snapshot {
                out: "s.ppm".into(),
                size: Some((800.0, 500.0)),
                menu: Some(5),
                project: Some("p.zproj".into()),
                zoom: None,
            })
        );
        assert!(parse(&args("snapshot")).is_err());
        assert_eq!(
            parse(&args(
                "play p.zproj --device BuiltInSpeakerDevice --seconds 2.5"
            )),
            Ok(Command::Play {
                project: "p.zproj".into(),
                device: Some(DeviceId("BuiltInSpeakerDevice".into())),
                seconds: Some(2.5),
                options: play::PlayOptions::default(),
            })
        );
        assert_eq!(
            parse(&args(
                "play p --driver Wasapi --buffer 32 --threads 11 --ahead 0 --perf --silent"
            )),
            Ok(Command::Play {
                project: "p".into(),
                device: None,
                seconds: None,
                options: play::PlayOptions {
                    driver: Some("Wasapi".into()),
                    buffer: Some(32),
                    threads: Some(11),
                    ahead_ms: Some(0),
                    perf: true,
                    silent: true,
                },
            })
        );
        assert!(parse(&args("play p --buffer 0")).is_err());
        assert!(parse(&args("play p --threads x")).is_err());
        assert!(parse(&args("play")).is_err(), "a project is required");
        assert!(parse(&args("play p --seconds -1")).is_err());
        assert!(parse(&args("play p --device")).is_err());
        assert_eq!(
            parse(&args("icon Zonus.iconset")),
            Ok(Command::Icon {
                dir: "Zonus.iconset".into()
            })
        );
        assert!(parse(&args("icon")).is_err(), "a directory is required");
        assert!(parse(&args("bounce")).is_err());
    }
}
