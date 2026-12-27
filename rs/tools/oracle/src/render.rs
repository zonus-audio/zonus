//! A project rendered as the app exports it: opened at the rate it was saved at, the master ensured,
//! stretches at final quality, the master mix from 0 to the end of the content in blocks of 512, as a
//! 32-bit float WAV. `ZONUS_RENDER_START`, `ZONUS_RENDER_END` (seconds) and `ZONUS_RENDER_RATE` change
//! the range and the rate.
//!
//! The devices are made by the app's own factory from its bundle: `ZONUS_RUST_DEVICES_CLAP`, else this
//! checkout's `devices/build-rust/ZonusDevices.clap` (`devices/scripts/build-rust-bundle.sh`). Without
//! it every device is a stand-in and a project with devices fails. Hosted plug-ins resolve among those
//! scanned in-process from `ZONUS_ORACLE_PLUGINS` (paths separated by `;`), else the corpus's
//! `plugins/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zonus_device_chain::ChainedDeviceFactory;
use zonus_engine::engine::Engine;
use zonus_engine::offline_renderer::{Options, render_to_file};
use zonus_engine::runtime::{BuildOptions, build_with_devices};
use zonus_engine::runtime_devices::NoDevices;
use zonus_engine::transport::Transport;
use zonus_model::bundle;
use zonus_model::project::Project;
use zonus_plugin_api::devices::DeviceFactory;
use zonus_plugin_host::clap::HostTheme;

use crate::dump::{rate_for, read_manifest};

/// The block size of every render.
pub const BLOCK: usize = 512;

fn env_seconds(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok())
}

/// A corpus project opened for a render: at the rate it was saved at, the master
/// ensured. Also the archive's working folder, to remove when done.
pub(crate) fn open_project(input: &Path) -> Result<(Project, f64, Option<PathBuf>), String> {
    let rate = rate_for(&read_manifest(input));
    let mut project = crate::session::oracle_project();
    let working = bundle::load_any(&mut project, input).map_err(|e| e.to_string())?;
    project.ensure_master_track();
    zonus_engine::freeze_store::restore_frozen_tracks(&mut project);
    Ok((project, rate, working))
}

/// Held by every test that makes devices. A CLAP plug-in's main-thread functions are for one main
/// thread, while tests run on several.
#[cfg(test)]
pub(crate) static BUNDLE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The devices' bundle, or none when it is not built.
pub(crate) fn device_bundle() -> Option<PathBuf> {
    std::env::var_os("ZONUS_RUST_DEVICES_CLAP")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../devices/build-rust/ZonusDevices.clap"),
            )
        })
        .filter(|p| p.exists())
}

/// The bundle of a test that needs the devices: a missing one is a failure, not a skipped test.
#[cfg(test)]
pub(crate) fn require_device_bundle() -> PathBuf {
    device_bundle().expect(
        "the devices' bundle is missing: run devices/scripts/build-rust-bundle.sh \
         (or set ZONUS_RUST_DEVICES_CLAP)",
    )
}

/// Where hosted plug-ins are looked for: `ZONUS_ORACLE_PLUGINS`,
/// `;`-separated paths (or identifiers: an `AudioUnit:...` one is skipped, the scan reads the AU
/// registry itself), of which those on disk are scanned; unset, the corpus's `plugins/` and the
/// Zonus per-device CLAP and VST3 products (a few files: a whole folder scanned in-process is slow).
fn plugin_dirs() -> Vec<PathBuf> {
    plugin_dirs_from(std::env::var("ZONUS_ORACLE_PLUGINS").ok().as_deref())
}

/// The hosted plug-ins' paths of a `;`-separated list (`plugin_dirs_from`'s explicit case).
#[cfg(test)]
pub(crate) fn plugin_dirs_from_list(list: &str) -> Vec<PathBuf> {
    plugin_dirs_from(Some(list))
}

fn plugin_dirs_from(list: Option<&str>) -> Vec<PathBuf> {
    let dirs: Vec<PathBuf> = match list {
        Some(list) => list
            .split(';')
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(PathBuf::from)
            .collect(),
        None => {
            let mut d: Vec<PathBuf> = crate::session::oracle_root()
                .map(|r| r.join("plugins"))
                .into_iter()
                .collect();
            if let Some(home) = std::env::var_os("HOME") {
                let lib = PathBuf::from(home).join("Library/Audio/Plug-Ins");
                for name in ["Zonus Gain", "Zonus Delay", "Zonus FM Six"] {
                    d.push(lib.join("CLAP").join(format!("{name}.clap")));
                    d.push(lib.join("VST3").join(format!("{name}.vst3")));
                }
            }
            d
        }
    };
    dirs.into_iter().filter(|d| d.exists()).collect()
}

type Scanned = (Vec<PathBuf>, Vec<zonus_plugin_api::PluginDescriptor>);

/// The hosted plug-ins under `dirs`, scanned in-process once per run and list.
fn known_plugins(dirs: &[PathBuf]) -> Vec<zonus_plugin_api::PluginDescriptor> {
    static FOUND: std::sync::Mutex<Vec<Scanned>> = std::sync::Mutex::new(Vec::new());
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, d)) = found.iter().find(|(k, _)| k.as_slice() == dirs) {
        return d.clone();
    }
    let d = zonus_plugin_host::formats::scan_in_process(dirs);
    found.push((dirs.to_vec(), d.clone()));
    d
}

/// The app's factory over the devices' bundle, resolving hosted plug-ins among those under `plugins`;
/// without a bundle every device is a stand-in. A bundle that does not open is an error.
pub(crate) fn device_factory(plugins: &[PathBuf]) -> Result<Box<dyn DeviceFactory>, String> {
    let Some(bundle) = device_bundle() else {
        return Ok(Box::new(NoDevices));
    };
    let known = known_plugins(plugins);
    let chain = ChainedDeviceFactory::open(&[bundle], &known, &HostTheme::default());
    match chain.failures().first() {
        Some(why) => Err(format!("the device bundle did not open: {why}")),
        None => Ok(Box::new(chain)),
    }
}

/// Render `input` into `out`; prints the devices and the peak. The rendered length in samples.
pub fn render_project(input: &Path, out: &Path) -> Result<usize, String> {
    render_project_with(input, out, &plugin_dirs())
}

/// [`render_project`], the hosted plug-ins resolved among those under `plugins`, on
/// `ZONUS_RENDER_THREADS` threads (1 when unset).
pub fn render_project_with(input: &Path, out: &Path, plugins: &[PathBuf]) -> Result<usize, String> {
    let threads = std::env::var("ZONUS_RENDER_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    render_project_on(input, out, plugins, threads)
}

/// [`render_project_with`] on `threads` threads (the engine's parallel tracks).
pub fn render_project_on(
    input: &Path,
    out: &Path,
    plugins: &[PathBuf],
    threads: usize,
) -> Result<usize, String> {
    let (mut project, rate, working) = open_project(input)?;
    let mut factory = device_factory(plugins)?;
    let mut engine = Engine::new(Arc::new(Transport::new()));
    engine.set_render_threads(threads, None);
    let opts = BuildOptions {
        sample_rate: rate,
        block: BLOCK,
        final_quality: true,
    };
    let devices = build_with_devices(&mut project, &mut engine, &opts, factory.as_mut())?;
    for t in engine.tracks() {
        let n: usize = (0..t.num_fx_trees())
            .filter_map(|k| t.fx_tree_graph(k))
            .map(|g| g.num_effects())
            .sum();
        if n > 0 {
            println!("       track \"{}\": {n} device(s)", t.name());
        }
    }
    let missing = devices.missing();
    for m in &missing {
        println!(
            "       MISSING device \"{}\" ({}) on \"{}\": {}",
            m.name, m.identifier, m.track_name, m.reason
        );
    }
    let content_end = engine.content_end() as f64 / rate;
    let from = (env_seconds("ZONUS_RENDER_START").unwrap_or(0.0) * rate).round() as i64;
    let to = (env_seconds("ZONUS_RENDER_END").unwrap_or(content_end) * rate).round() as i64;
    if to <= from {
        return Err(format!(
            "the range is empty ({from}..{to} samples; content ends at {content_end:.3} s)"
        ));
    }
    let r = render_to_file(
        &mut engine,
        &Options {
            from,
            to,
            tail: 0,
            track_index: -1,
        },
        out,
        32,
        &mut |_| true,
    );
    // The processors go before the instances that own them.
    drop(engine);
    drop(devices);
    if let Some(dir) = working {
        let _ = std::fs::remove_dir_all(dir);
    }
    r?;
    if !missing.is_empty() {
        return Err(format!("{} device(s) could not be made", missing.len()));
    }
    let wav = crate::wav::parse(&std::fs::read(out).map_err(|e| e.to_string())?)?;
    let peak = wav.samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!(
        "       length {} samples ({:.3} s) at {rate} Hz, {} ch, peak {peak:.6} ({:.2} dBFS)",
        wav.frames(),
        wav.frames() as f64 / rate,
        wav.channels,
        crate::wav::dbfs(f64::from(peak))
    );
    Ok(wav.frames())
}

pub fn render_to(input: &str, out: &str) -> Result<bool, String> {
    println!("[oracle: render] {input} -> {out}");
    if device_bundle().is_none() {
        eprintln!("WARNING: the devices' bundle is not built, so every device is a stand-in");
    }
    render_project(Path::new(input), Path::new(out)).map(|_| true)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    /// `ZONUS_ORACLE_PLUGINS`: what is on disk is kept, an AU identifier is left to the registry; and
    /// the corpus's `plugins/` are scanned when it is unset.
    #[test]
    fn the_plug_ins_are_found_where_the_list_names_them() {
        let here = env!("CARGO_MANIFEST_DIR");
        let list = format!("{here}; AudioUnit:aufx,zgai,Zonu ;/no/such/plugin.vst3;;{here}/src");
        assert_eq!(
            super::plugin_dirs_from(Some(&list)),
            vec![PathBuf::from(here), PathBuf::from(format!("{here}/src"))]
        );
        let corpus = super::plugin_dirs_from(None);
        if corpus.is_empty() {
            println!("SKIPPED: no corpus plugins/ here");
            return;
        }
        let _one_main_thread = super::BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let found = zonus_plugin_host::formats::scan_in_process(&corpus);
        println!("{} plug-ins scanned from {:?}", found.len(), corpus);
        assert!(!found.is_empty());
    }

    const BUNDLE_SR: f64 = 48000.0;

    /// A track playing `signal` (both channels) through the chain `chain` builds on it -- devices
    /// added as the "+" insert adds them, from the catalog -- rendered through the bundle as the app
    /// plays it: the master, channel 0. None without a bundle.
    fn render_through_bundle(
        tag: &str,
        signal: &[f32],
        chain: &dyn Fn(&mut super::Project, zonus_box::Uuid),
    ) -> Option<Vec<f32>> {
        use super::{Arc, BuildOptions, Engine, Options, Project, Transport, build_with_devices};
        use zonus_box::Uuid;
        use zonus_model::project::ClipInput;
        if super::device_bundle().is_none() {
            println!("SKIPPED: the devices' bundle is not built");
            return None;
        }
        let _one_main_thread = super::BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = std::env::temp_dir().join(format!("zonus-oracle-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let wav = tmp.join("in.wav");
        let spec = zonus_wav::WavSpec {
            channels: 2,
            sample_rate: BUNDLE_SR as u32,
            format: zonus_wav::SampleFormat::Float32,
        };
        zonus_wav::write_file(&wav, spec, None, &[signal, signal]).unwrap();
        let mut p: Project = crate::session::oracle_project();
        p.set_sample_rate(BUNDLE_SR);
        let t = p.add_track("T", Uuid::nil());
        let input = ClipInput {
            name: "in".into(),
            length: signal.len() as i64,
            source_rate: BUNDLE_SR,
            media: wav.to_string_lossy().into_owned(),
            ..ClipInput::default()
        };
        assert!(!p.add_clip(t, &input, "").is_nil());
        p.ensure_master_track();
        chain(&mut p, t);
        let mut factory = super::device_factory(&[]).expect("the bundle opens");
        let mut e = Engine::new(Arc::new(Transport::new()));
        let opts = BuildOptions {
            sample_rate: BUNDLE_SR,
            block: super::BLOCK,
            final_quality: true,
        };
        let devices = build_with_devices(&mut p, &mut e, &opts, factory.as_mut()).unwrap();
        assert!(devices.missing().is_empty(), "every device made");
        let opts = Options {
            from: 0,
            to: signal.len() as i64,
            tail: 0,
            track_index: -1,
        };
        let r = zonus_engine::offline_renderer::render(&mut e, &opts, &mut |_| true).unwrap();
        drop(e);
        drop(devices);
        let _ = std::fs::remove_dir_all(&tmp);
        Some(r.audio.channel(0).to_vec())
    }

    /// The Shunt through the bundle (a parallel gain at 0.5 beside a Shunt
    /// gives the wet 0.5 and the dry 1.0, so 1.5): a pass-through, so a parallel branch of it puts
    /// the dry back beside an effect.
    #[test]
    fn a_shunt_passes_its_input_and_beside_a_gain_puts_the_dry_back() {
        use super::Project;
        use zonus_box::Uuid;
        let dc = vec![0.25f32; 8 * super::BLOCK];
        let mid = dc.len() / 2;
        let level = |tag: &str, chain: &dyn Fn(&mut Project, Uuid)| {
            render_through_bundle(tag, &dc, chain).map(|v| v[mid])
        };
        let gain = |p: &mut Project, t: Uuid| {
            let g = p.add_effect(t, "gain");
            assert!(!g.is_nil(), "a Gain added");
            p.set_effect_param(g, "gain", 0.5);
            g
        };
        let shunt = |p: &mut Project, t: Uuid| {
            let s = p.add_effect(t, "shunt");
            assert!(!s.is_nil(), "a Shunt added from the catalog");
            s
        };
        let Some(dry) = level("shunt-dry", &|_, _| {}) else {
            return;
        };
        let got = [
            level("shunt-alone", &|p, t| {
                shunt(p, t);
            }),
            level("shunt-gain", &|p, t| {
                gain(p, t);
            }),
            level("shunt-parallel", &|p, t| {
                let g = gain(p, t);
                let s = shunt(p, t);
                p.move_effect_parallel(t, s, g);
            }),
        ]
        .map(|v| v.unwrap() / dry);
        let want = [1.0, 0.5, 1.5];
        assert!(
            got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-4),
            "against the dry track ({dry}): a Shunt alone, a Gain at 0.5, the two in parallel: \
             {got:?}, want {want:?}"
        );
    }

    /// The pitch of `x` over a span, from its zero crossings.
    fn hz(x: &[f32]) -> f64 {
        let crossings = x
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        crossings as f64 / 2.0 / (x.len() as f64 / BUNDLE_SR)
    }

    /// The Whammy (0.8: "a continuously swept pitch wants a pedal, and a pedal wants MIDI") through
    /// the bundle: in its first mode the heel plays the note as written and the toe an octave up,
    /// and an envelope on the pedal -- what a controller writes ("Written by MIDI CC") -- sweeps
    /// the pitch while the render runs.
    #[test]
    fn the_whammys_pedal_takes_a_tone_up_an_octave_and_its_envelope_moves_it() {
        use super::Project;
        use zonus_box::Uuid;
        use zonus_model::automation_curve::AutomationPoint;
        let len = (BUNDLE_SR * 2.0) as usize;
        let tone: Vec<f32> = (0..len)
            .map(|i| {
                (0.5 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / BUNDLE_SR).sin()) as f32
            })
            .collect();
        let whammy = |p: &mut Project, t: Uuid, pedal: f32| {
            let w = p.add_effect(t, "whammy");
            assert!(!w.is_nil(), "a Whammy added from the catalog");
            p.set_effect_param(w, "pedal", pedal);
            w
        };
        // The second half second of the first and of the second second: past the shifter's start.
        let (first, second) = (len / 4..len / 2, 3 * len / 4..len);
        let Some(heel) = render_through_bundle("whammy-heel", &tone, &|p, t| {
            whammy(p, t, 0.0);
        }) else {
            return;
        };
        let toe = render_through_bundle("whammy-toe", &tone, &|p, t| {
            whammy(p, t, 1.0);
        })
        .unwrap();
        let swept = render_through_bundle("whammy-swept", &tone, &|p, t| {
            let w = whammy(p, t, 0.0);
            let lane = p.add_automation_lane(w, &zonus_model::schema::param_key("pedal"));
            assert!(!lane.is_nil(), "an envelope on the pedal");
            let at = |pos: usize, value: f64| AutomationPoint {
                pos: pos as i64,
                value,
                curve: zonus_model::automation_curve::HOLD,
                tension: 0.0,
            };
            p.set_automation_points(lane, vec![at(0, 0.0), at(len / 2, 1.0)]);
        })
        .unwrap();
        let got = [
            hz(&heel[second.clone()]),
            hz(&toe[second.clone()]),
            hz(&swept[first]),
            hz(&swept[second]),
        ];
        let want = [440.0, 880.0, 440.0, 880.0];
        assert!(
            got.iter()
                .zip(want)
                .all(|(g, w)| (g / w - 1.0).abs() < 0.02),
            "heel, toe, and the envelope's heel then toe: {got:?} Hz, want {want:?}"
        );
    }
}
