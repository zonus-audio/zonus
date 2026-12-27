//! Wave 2g: the IR player's editor (C++ `IrView`), without a window: the C++ view's size with
//! every parameter on screen, the empty picture saying the audio passes through, a file chosen
//! (as the dialog answers) read and written into the state's node, the picture and the top row
//! following it, START's window drawn over it, a file that is not audio refused with its reason;
//! and a snapshot.

use super::modulation::{all_but_mute_dry, on_screen, open_kit, snapshot};
use super::time::{all_inside, picture_rect};
use super::*;
use zonus_devices::editor_kit::{KitApp, Readout};
use zonus_devices::irplayer::editor::{EMPTY, IrPicture, PROMPT};
use zonus_devices::irplayer::impulse::{Impulse, KEY};
use zonus_devices::irplayer::{self, START};
use zonus_ui_baseview::PendingFile;

type IrOpen = Open<KitApp<IrPicture>>;

fn open() -> IrOpen {
    open_kit(&irplayer::DEF, &irplayer::editor::EDITOR)
}

fn readout(o: &IrOpen) -> (String, bool) {
    let id = o.app.probe().unwrap().readout.expect("a read-out");
    let r = o.ui.widget::<Readout>(id).unwrap();
    (r.text().to_owned(), r.alert())
}

fn picture(o: &IrOpen) -> &IrPicture {
    o.ui.widget::<IrPicture>(o.app.probe().unwrap().picture)
        .unwrap()
}

/// The dialog answering `path` after one update that finds it still open, then the next.
fn choose(o: &mut IrOpen, path: std::path::PathBuf) {
    let id = o.app.probe().unwrap().picture;
    let mut asked = false;
    let answer = std::future::poll_fn(move |_| {
        if std::mem::replace(&mut asked, true) {
            std::task::Poll::Ready(Some(path.clone()))
        } else {
            std::task::Poll::Pending
        }
    });
    o.ui.with_widget::<IrPicture, _>(id, |p, _| p.choose(PendingFile::from_future(answer)));
    o.frame(Duration::from_millis(33));
    assert!(o.app.poll(), "an open dialog keeps the editor polling");
    o.frame(Duration::from_millis(33));
}

fn fixture(file: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/irplayer")
        .join(file)
}

#[test]
fn ir_player_editor_is_the_cpp_views_size_with_every_parameter_on_screen() {
    let size = irplayer::DEF.editor.unwrap().size();
    println!("IR player editor {size:?}");
    assert_eq!(size, (620, 340));
    let o = open();
    assert_eq!(
        on_screen(&o, &irplayer::DEF),
        all_but_mute_dry(&irplayer::DEF)
    );
    all_inside(&o, "irplayer", size);
    let order: Vec<&str> = o
        .app
        .knobs
        .iter()
        .map(|k| irplayer::DEF.params[k.index].key)
        .collect();
    assert_eq!(
        order,
        ["start", "length", "lowcut", "highcut", "mix", "output"]
    );
    let (rect, psize) = picture_rect(&o);
    println!("picture {rect:?}; read-out {:?}", readout(&o));
    assert!(psize.w > 590.0 && psize.h > 150.0);
    assert_eq!(readout(&o), (PROMPT.to_owned(), false));
    println!("nothing loaded: {EMPTY:?}");
    assert!(picture(&o).shown().is_none() && picture(&o).caption().is_none());
}

#[test]
fn ir_player_editor_loads_a_chosen_file_into_the_state_and_draws_it() {
    let mut o = open();
    choose(&mut o, fixture("room-stereo-48k-24bit.wav"));
    let node = o.context.extra(KEY).expect("the editor wrote the response");
    let imp = Impulse::from_value(&node).unwrap();
    let shown = picture(&o).shown().unwrap().clone();
    println!(
        "loaded {:?}: {} channels of {} at {} Hz; shown {} samples; read-out {:?}; {:?}",
        imp.name,
        imp.channels.len(),
        imp.frames(),
        imp.rate,
        shown.samples.len(),
        readout(&o),
        picture(&o).caption()
    );
    assert_eq!(
        (imp.channels.len(), imp.frames(), imp.rate),
        (2, 12_000, 48_000.0)
    );
    assert_eq!(shown.samples, imp.channels[0]);
    assert_eq!(readout(&o), ("room-stereo-48k-24bit".to_owned(), false));
    assert_eq!(
        picture(&o).caption().unwrap(),
        "250 ms loaded  \u{b7}  250 ms in use  \u{b7}  2 channels  \u{b7}  carried inside the \
         project, not referenced"
    );
    assert!(
        !o.app.poll(),
        "the dialog answered: nothing left to poll for"
    );

    // START's window over it: 50 ms in, 200 ms of it in use.
    o.context.set(START, 50.0);
    o.frame(Duration::from_millis(16));
    let w = picture(&o).window().unwrap();
    println!(
        "START at 50 ms: the window {w:?}; {:?}",
        picture(&o).caption()
    );
    assert_eq!((w.from, w.take), (2400, 9600));
    snapshot(&mut o, "irplayer", (620, 340));

    // A file that is not audio: the reason, and the response stays.
    let bad = std::env::temp_dir().join(format!("zonus-irplayer-{}.wav", std::process::id()));
    std::fs::write(&bad, b"this is not a sound file").unwrap();
    choose(&mut o, bad.clone());
    let (text, alert) = readout(&o);
    println!("a file that is not audio: {text:?} (alert {alert})");
    assert!(alert && text.starts_with("Zonus cannot read zonus-irplayer-"));
    assert_eq!(o.context.extra(KEY), Some(node));
    let _ = std::fs::remove_file(bad);
}

#[test]
fn ir_player_editor_with_nothing_loaded_snapshots() {
    let mut o = open();
    snapshot(&mut o, "irplayer-empty", (620, 340));
}
