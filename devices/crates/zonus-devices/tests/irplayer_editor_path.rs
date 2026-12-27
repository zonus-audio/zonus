//! The IR player's response replaced while it plays, through the path its editor takes: an
//! instance made by a CLAP library in this process (the IR player's definition with an editor that
//! keeps the context the host's `clap.gui` gives it, since the real editor needs a real view), the
//! editor's own loading code (`IrPicture::load`) reading a file and writing the node with
//! `EditorContext::set_extra`, the SDK preparing it on the editor's thread and the
//! processor taking it at the next block.

use std::cell::RefCell;
use std::ffi::{c_char, c_void};

use zonus_device_sdk::clap::{CLAP_VERSION, clap_plugin_entry_t};
use zonus_device_sdk::{DeviceDef, EditorContext, EditorFactory, EditorHandle, Parent, State};
use zonus_device_testkit::Library;
use zonus_device_testkit::null::{noise, peak_diff_db};
use zonus_devices::editor_kit::Picture;
use zonus_devices::irplayer::editor::IrPicture;
use zonus_devices::irplayer::impulse::{Impulse, KEY};
use zonus_devices::irplayer::{self, IrPlayer};

use crate::bundles::rust_bundle;
use crate::irplayer::{B, id_of, opened, run, state_blob};
use crate::irplayer_fixtures as fixtures;

thread_local! {
    static OPENED: RefCell<Option<EditorContext>> = const { RefCell::new(None) };
}

struct Keep;

impl EditorFactory for Keep {
    fn size(&self) -> (u32, u32) {
        (620, 340)
    }

    fn open(
        &self,
        context: EditorContext,
        _: Parent,
        _: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        OPENED.set(Some(context));
        struct Handle;
        impl EditorHandle for Handle {
            fn resize(&mut self, _: u32, _: u32) {}
            fn show(&mut self) {}
            fn hide(&mut self) {}
        }
        Ok(Box::new(Handle))
    }
}

static KEEP: Keep = Keep;

/// The IR player but for its editor (and its id, so no other library's registry is mistaken for
/// this one's).
static KEPT: DeviceDef = DeviceDef {
    id: "irplayerkept",
    name: "IR Player",
    category: "Colour",
    features: &["audio-effect", "distortion", "stereo"],
    params: &irplayer::PARAMS,
    create: || Box::new(IrPlayer::default()),
    editor: Some(&KEEP),
    prepare: Some(irplayer::prepare),
    ..DeviceDef::DEFAULTS
};

static DEFS: [&DeviceDef; 1] = [&KEPT];

unsafe extern "C" fn init(_: *const c_char) -> bool {
    zonus_device_sdk::init(&DEFS);
    true
}

unsafe extern "C" fn deinit() {}

unsafe extern "C" fn get_factory(id: *const c_char) -> *const c_void {
    zonus_device_sdk::init(&DEFS);
    // SAFETY: the host passes a NUL-terminated id.
    unsafe { zonus_device_sdk::clap_factory(id) }
}

static ENTRY: clap_plugin_entry_t = clap_plugin_entry_t {
    clap_version: CLAP_VERSION,
    init: Some(init),
    deinit: Some(deinit),
    get_factory: Some(get_factory),
};

#[test]
fn ir_player_takes_a_file_its_editor_loads_while_it_plays_at_the_next_block() {
    let lib = Library::from_entry(&ENTRY).expect("the in-process library");
    let mut i = lib
        .create(&zonus_device_sdk::plugin_id("irplayerkept"))
        .expect("the IR player with the keeping editor");
    // LOW CUT at 150 Hz throughout, away from the 20 Hz corner whose rounding a different history
    // keeps alive (irplayer.rs), so two histories meet within a block.
    i.set_values(&[(id_of(&i, "lowcut"), 150.0)]);
    i.activate(48_000.0, B as u32);
    assert!(i.open_editor(std::ptr::NonNull::<u8>::dangling().as_ptr().cast()));
    let ctx = OPENED.take().expect("the editor opened");
    let x = vec![noise(1, 24_000), noise(2, 24_000)];
    let wire = run(
        &mut i,
        &x[..].iter().map(|c| c[..4096].to_vec()).collect::<Vec<_>>(),
        &[],
    );
    assert_eq!(wire[0], x[0][..4096], "nothing loaded: a wire");

    // The editor loads the cabinet: from the next block on, the cabinet.
    let mut editor = IrPicture::new(&ctx);
    editor.load(&ctx, &fixtures::named("cab-mono-48k-16bit.wav").path());
    println!("the editor says {:?}", editor.message());
    let first = run(&mut i, &x, &[]);
    let cab =
        irplayer::load_file(&fixtures::named("cab-mono-48k-16bit.wav").path(), 48_000.0).unwrap();
    let mut cab_ref = opened(
        &rust_bundle(),
        &state_blob(&cab, &[("lowcut", 150.0)]),
        48_000.0,
    );
    let want = run(&mut cab_ref, &x, &[]);
    let d = peak_diff_db(&first, &want);
    println!("after the editor loaded the cab: against a device opened with it, {d:.1} dBFS");
    assert!(d <= -140.0);

    // While it plays, the room: taken at the next block, saved with the state.
    editor.load(&ctx, &fixtures::named("room-stereo-48k-24bit.wav").path());
    let after = run(&mut i, &x, &[]);
    let still_cab = run(&mut cab_ref, &x, &[]);
    let room = irplayer::load_file(
        &fixtures::named("room-stereo-48k-24bit.wav").path(),
        48_000.0,
    )
    .unwrap();
    let mut reference = opened(
        &rust_bundle(),
        &state_blob(&room, &[("lowcut", 150.0)]),
        48_000.0,
    );
    let want = run(&mut reference, &x, &[]);
    // The low and high cuts carry on from the cabinet's input: what they ring of it is the only
    // difference, and it has died away within a few thousand samples, to their rounding.
    let late: Vec<Vec<f32>> = after.iter().map(|c| c[8192..].to_vec()).collect();
    let late_want: Vec<Vec<f32>> = want.iter().map(|c| c[8192..].to_vec()).collect();
    let d = peak_diff_db(&late, &late_want);
    // The second block: the first holds the cuts' ring of what the cabinet played (1.5 ms at
    // 150 Hz).
    let head =
        |v: &[Vec<f32>]| -> Vec<Vec<f32>> { v.iter().map(|c| c[B..2 * B].to_vec()).collect() };
    let (room_now, cab_now) = (
        peak_diff_db(&head(&after), &head(&want)),
        peak_diff_db(&head(&after), &head(&still_cab)),
    );
    println!(
        "its second block: {room_now:.1} dBFS from the room, {cab_now:.1} dBFS from the cab it played"
    );
    assert!(
        room_now <= -60.0 && cab_now > -20.0,
        "the room from the next block on"
    );
    let saved = State::from_bytes(&i.save_state()).unwrap();
    let saved_name = Impulse::from_state(&saved).unwrap().name;
    println!(
        "the room loaded while playing: from 8192 samples on {d:.1} dBFS from a device opened with \
         it; the editor reads {:?}; the saved state carries {saved_name:?}",
        ctx.extra(KEY)
            .and_then(|n| Impulse::from_value(&n))
            .map(|i| i.name)
    );
    assert!(d <= -100.0);
    assert_eq!(saved_name, "room-stereo-48k-24bit");
    i.close_editor();
}
