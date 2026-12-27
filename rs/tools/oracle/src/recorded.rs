//! What the corpus says a project, a script or an imported session has to give, under
//! `<corpus>/recorded/`, and the renders of every project compared with it. Test code only.
//!
//! The renders were made on 2026-12-23 by the last build before the project format, the devices'
//! arithmetic and the helpers were replaced, so they say whether a project still sounds as it did.
//! `README.md` there names the few recorded later. The documents were recorded on 2026-12-24, after
//! they had been compared with the answers used until then.
//!
//! With `ZONUS_ORACLE_RECORD=1` a document that differs is written down instead of failing. Read what
//! changed before you keep it.

use std::path::{Path, PathBuf};

use zonus_box::{Value, json};

use crate::render::{BUNDLE_LOCK, render_project_with, require_device_bundle};
use crate::wav::{self, Audio};

/// The largest difference a render may have from its recording, in dBFS: 3e-5.
const FLOOR_DBFS: f64 = -90.0;

/// Projects held by another number, each with why.
const OTHER_FLOORS: [(&str, f64, &str); 1] = [(
    "filter",
    -80.0,
    "its values are held as given since 2026-12-24, which moves the sweep by up to 8e-5",
)];

/// The doubler is seeded from the clock: no two renders are the same, so its level (dBFS, left and
/// right) and the correlation of the channels are held instead, the mean of 64 renders of the build of
/// 2026-12-23. A single render strays from it by 0.6 dB and 0.06.
const DOUBLER: [f64; 3] = [-27.34, -26.69, 0.67];

/// How many renders of the doubler are averaged.
const INSTANCES: usize = 32;

/// What is wrong with the document `now`, against the one recorded as `<kind>/<name>.json`.
pub(crate) fn difference(corpus: &Path, kind: &str, name: &str, now: &Value) -> Option<String> {
    let file = corpus.join("recorded").join(kind).join(format!("{name}.json"));
    // Through text, as the recorded one comes: an integral double reads back the same way.
    let text = json::to_string(now, json::Spacing::Pretty) + "\n";
    let now = json::parse(&text).unwrap();
    let recorded = std::fs::read_to_string(&file)
        .map_err(|e| format!("{}: {e}", file.display()))
        .and_then(|t| json::parse(&t).map_err(|e| format!("{}: {e}", file.display())));
    let found = match recorded {
        Ok(recorded) => crate::graph::first_difference(&recorded, &now),
        Err(e) => Some(e),
    }?;
    if std::env::var_os("ZONUS_ORACLE_RECORD").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        println!("recorded {kind}/{name}");
        return None;
    }
    Some(format!("{kind}/{name}: {found}"))
}

/// The recorded render of a project, by its folder in the corpus.
pub(crate) fn recording(corpus: &Path, folder: &str, name: &str) -> PathBuf {
    corpus
        .join("recorded/renders")
        .join(folder)
        .join(format!("{name}.wav"))
}

/// The corpus's projects as (folder, name), without those of the Z-FX package, whose renders the
/// package's own repository holds.
pub(crate) fn projects(corpus: &Path) -> Vec<(String, String)> {
    let entries = |dir: &Path| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect::<Vec<_>>()
    };
    let name = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut all: Vec<_> = entries(corpus)
        .iter()
        .flat_map(|folder| {
            entries(folder)
                .into_iter()
                .filter(|p| p.extension().is_some_and(|x| x == "zproj"))
                .map(|p| (name(folder), name(&p)))
                .collect::<Vec<_>>()
        })
        .filter(|(_, n)| !n.starts_with("zfx"))
        .collect();
    all.sort();
    all
}

/// The hosted plug-ins the corpus's projects use, as its `subjects.txt` lists them.
pub(crate) fn hosted_plugins(corpus: &Path) -> Vec<PathBuf> {
    let list = std::fs::read_to_string(corpus.join("2026-10-21-hosted/subjects.txt"));
    crate::render::plugin_dirs_from_list(list.unwrap_or_default().trim())
}

fn read(path: &Path) -> Result<Audio, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    wav::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Each channel's level in dB and the correlation of the two, over the 2.9 s the signal plays.
fn level_and_width(a: &Audio) -> [f64; 3] {
    let frames = (2.9 * f64::from(a.sample_rate)) as usize;
    let (mut lr, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
    for f in a.samples.chunks_exact(a.channels).take(frames) {
        let (l, r) = (f64::from(f[0]), f64::from(f[1]));
        lr += l * r;
        ll += l * l;
        rr += r * r;
    }
    let level = |sum: f64| wav::dbfs((sum / frames as f64).sqrt());
    [level(ll), level(rr), lr / (ll * rr).sqrt().max(1e-24)]
}

/// What is wrong with the render of one project, if anything.
fn judge(corpus: &Path, folder: &str, name: &str, tmp: &Path) -> Result<(), String> {
    let project = corpus.join(folder).join(format!("{name}.zproj"));
    let out = tmp.join(format!("{folder}-{name}.wav"));
    let render = || {
        render_project_with(&project, &out, &hosted_plugins(corpus)).and_then(|_| read(&out))
    };
    let got = render()?;
    if name == "doubler" {
        let mut mean = level_and_width(&got).map(|v| v / INSTANCES as f64);
        for _ in 1..INSTANCES {
            for (m, v) in mean.iter_mut().zip(level_and_width(&render()?)) {
                *m += v / INSTANCES as f64;
            }
        }
        println!("{folder}/{name}: level and width {mean:.3?}, recorded {DOUBLER:?}");
        let near = |i: usize, limit: f64| (DOUBLER[i] - mean[i]).abs() <= limit;
        return (near(0, 0.5) && near(1, 0.5) && near(2, 0.1))
            .then_some(())
            .ok_or_else(|| format!("level or width moved to {mean:.3?}, recorded {DOUBLER:?}"));
    }
    let want = read(&recording(corpus, folder, name))?;
    let shape = |a: &Audio| (a.sample_rate, a.channels, a.frames());
    if shape(&want) != shape(&got) {
        return Err(format!("recorded {:?}, now {:?}", shape(&want), shape(&got)));
    }
    let (peak, frame, channel) = wav::peak_difference(&want, &got);
    let db = wav::dbfs(peak);
    let floor = OTHER_FLOORS
        .iter()
        .find(|(n, ..)| *n == name)
        .map_or(FLOOR_DBFS, |(_, floor, _)| *floor);
    println!("{folder}/{name}: difference {db:.1} dBFS, limit {floor:.1} dBFS");
    if db > floor {
        return Err(format!(
            "differs by {db:.1} dBFS at frame {frame} channel {channel}, limit {floor:.1} dBFS"
        ));
    }
    Ok(())
}

#[test]
fn every_project_renders_as_recorded() {
    let Some(corpus) = crate::session::oracle_root() else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    require_device_bundle();
    let _one_main_thread = BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = std::env::temp_dir().join(format!("zonus-oracle-render-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let all = projects(&corpus);
    let failures: Vec<_> = all
        .iter()
        .filter_map(|(folder, name)| {
            let e = judge(&corpus, folder, name, &tmp).err()?;
            Some(format!("{folder}/{name}: {e}"))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&tmp);
    println!("{} projects", all.len());
    assert!(all.len() > 60, "the corpus is not complete");
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Every device the bundle has is played by a project of the corpus.
#[test]
fn every_device_has_a_project() {
    let Some(corpus) = crate::session::oracle_root() else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    let bundle = require_device_bundle();
    let _one_main_thread = BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let factory = zonus_plugin_host::devices::BundleDeviceFactory::open(&bundle).unwrap();
    let texts: Vec<String> = projects(&corpus)
        .iter()
        .map(|(folder, name)| {
            let file = corpus.join(folder).join(format!("{name}.zproj/project.json"));
            std::fs::read_to_string(file).unwrap()
        })
        .collect();
    let without: Vec<String> = factory
        .device_ids()
        .into_iter()
        .filter(|id| {
            let named = format!("\"deviceId\": \"{id}\"");
            !texts.iter().any(|t| t.contains(&named))
        })
        .collect();
    assert!(without.is_empty(), "no project plays {without:?}");
}
