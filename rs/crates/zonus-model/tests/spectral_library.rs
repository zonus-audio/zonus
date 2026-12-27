//! A project's spectral analysis (C++ `SpectralLibrary`): asked for by fingerprint, computed while
//! allowed and written to the project's store, loaded from there next time even when computing is
//! not allowed, handed to the message thread by `poll`, and carried along when the project moves.

use std::time::{Duration, Instant};

use zonus_media::source::make_ram_source;
use zonus_model::spectral_library::SpectralLibrary;

fn files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |rd| {
        rd.filter_map(Result::ok)
            .filter(|e| zonus_media::spectral::store::is_analysis_file(&e.path()))
            .count()
    })
}

fn wait_for(lib: &mut SpectralLibrary, fp: u64) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while lib.bands_for(fp).is_none() {
        assert!(Instant::now() < deadline, "no analysis arrived");
        lib.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn bands_are_computed_kept_in_the_store_and_loaded_after() {
    let root = std::env::temp_dir().join(format!("zonus-spectral-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    let tone: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let source = make_ram_source(vec![tone.clone(), tone]);
    let fp = 0x1234_5678_9abc_def0;

    let mut lib = SpectralLibrary::new(|| true);
    lib.set_store_dir(Some(&a));
    lib.request_bands(fp, source.clone(), 48000.0, 0);
    wait_for(&mut lib, fp);
    assert_eq!(files(&a), 1, "written to the store");

    // Another session, computing not allowed: the file is loaded.
    let mut later = SpectralLibrary::new(|| false);
    later.set_store_dir(Some(&a));
    later.request_bands(fp, source, 48000.0, 0);
    wait_for(&mut later, fp);

    // Saved somewhere new: the analysis comes along.
    later.relocate(&b);
    assert_eq!((files(&a), files(&b)), (1, 1), "copied, the old one kept");
    assert_eq!(later.store_dir().as_deref(), Some(b.as_path()));
    later.reset();
    assert!(
        later.bands_for(fp).is_none(),
        "another project forgets what was found"
    );
    let _ = std::fs::remove_dir_all(&root);
}
