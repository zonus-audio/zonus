//! The bundle's device-files factory, called through the C layout the app declares.
//! Not through `clap_entry`: that fills this process's one device registry, which
//! `irplayer_editor_path.rs` fills with its own. The app's endpoint test loads the real bundle.

use std::ffi::{CString, c_void};
use std::path::Path;

use zonus_device_sdk::State;
use zonus_devices::device_files::{FACTORY, load_into_state};
use zonus_devices::irplayer::{audio_file::wav_bytes, impulse::Impulse};

fn call(id: &str, path: &Path, state: &[u8]) -> (bool, Vec<u8>) {
    unsafe extern "C" fn write(context: *mut c_void, bytes: *const u8, len: usize) {
        // SAFETY: the context is `call`'s vector.
        unsafe {
            (*context.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, len));
        }
    }
    let (id, path) = (
        CString::new(id).unwrap(),
        CString::new(path.to_str().unwrap()).unwrap(),
    );
    let mut answer = Vec::<u8>::new();
    // SAFETY: every pointer outlives the call.
    let loaded = unsafe {
        FACTORY.load.unwrap()(
            id.as_ptr(),
            path.as_ptr(),
            48_000.0,
            state.as_ptr(),
            state.len(),
            Some(write),
            std::ptr::from_mut(&mut answer).cast(),
        )
    };
    (loaded, answer)
}

#[test]
fn a_file_goes_into_the_state_beside_the_parameters() {
    let dir = std::env::temp_dir().join(format!("zonus-device-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Pulse.SDIR");
    let mut pulse = vec![0.0f32; 480];
    pulse[0] = 0.5;
    std::fs::write(&file, wav_bytes(&[pulse], 48_000)).unwrap();
    let state = {
        let mut state = State::new("irplayer");
        state.parameters.insert("mix".into(), 0.25);
        state.to_bytes()
    };
    let (loaded, answer) = call("irplayer", &file, &state);
    assert!(loaded, "{}", String::from_utf8_lossy(&answer));
    let after = State::from_bytes(&answer).unwrap();
    assert_eq!(after.device, "irplayer");
    assert_eq!(after.parameters.len(), 1);
    assert_eq!(after.value("mix"), Some(0.25));
    let impulse = Impulse::from_state(&after).unwrap();
    assert_eq!(impulse.name, "Pulse");
    assert_eq!(impulse.channels[0].len(), 480);

    std::fs::write(&file, "not audio").unwrap();
    for (id, path) in [
        ("irplayer", file.clone()),
        ("irplayer", dir.join("absent.wav")),
        ("gain", file),
    ] {
        let (loaded, reason) = call(id, &path, &state);
        assert!(!loaded && !reason.is_empty());
    }
    assert!(load_into_state("irplayer", &dir, f64::NAN, &state).is_err());
    let wav = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/irplayer/cab-mono-48k-16bit.wav");
    assert!(load_into_state("irplayer", &wav, 48_000.0, &[]).is_ok());
    let other = State::new("gain").to_bytes();
    assert!(load_into_state("irplayer", &wav, 48_000.0, &other).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
