//! The parallel engine against itself: every corpus project
//! rendered on one thread and on several is the same file, byte for byte. The tracks pull their
//! inputs in the serial engine's order, so no thread count may change a sample.

use std::path::{Path, PathBuf};

use crate::recorded::{hosted_plugins, projects};
use crate::render::{BUNDLE_LOCK, render_project_on, require_device_bundle};

/// `project` rendered at 1 and at each of `threads`; a difference named, else none.
fn same_on_every_thread_count(
    project: &Path,
    plugins: &[PathBuf],
    tmp: &Path,
    threads: &[usize],
) -> Result<(), String> {
    let name = project.file_stem().unwrap().to_string_lossy().into_owned();
    let one = tmp.join(format!("{name}-1.wav"));
    render_project_on(project, &one, plugins, 1)?;
    let reference = std::fs::read(&one).map_err(|e| e.to_string())?;
    for &n in threads {
        let out = tmp.join(format!("{name}-{n}.wav"));
        render_project_on(project, &out, plugins, n)?;
        let got = std::fs::read(&out).map_err(|e| e.to_string())?;
        if got != reference {
            let at = got.iter().zip(&reference).position(|(a, b)| a != b);
            return Err(format!(
                "{name}: {n} threads differ from 1 ({} vs {} bytes, first difference at byte {at:?})",
                got.len(),
                reference.len()
            ));
        }
        println!("{name:20} {n} threads: {} bytes, identical", got.len());
    }
    Ok(())
}

#[test]
fn every_corpus_project_renders_the_same_on_one_thread_and_on_several() {
    let Some(corpus) = crate::session::oracle_root() else {
        println!("SKIPPED: no oracle corpus");
        return;
    };
    require_device_bundle();
    let _one_main_thread = BUNDLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = std::env::temp_dir().join(format!("zonus-oracle-threads-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let plugins = hosted_plugins(&corpus);
    // The projects made for one device each have a single track, so they are left out.
    let failures: Vec<_> = projects(&corpus)
        .into_iter()
        .filter(|(folder, _)| !folder.ends_with("devices"))
        .filter_map(|(folder, name)| {
            let project = corpus.join(folder).join(format!("{name}.zproj"));
            same_on_every_thread_count(&project, &plugins, &tmp, &[2, 4, 8]).err()
        })
        .collect();
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(failures.is_empty(), "{failures:#?}");
}
