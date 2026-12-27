# GUI tests over the real app

The Rust app driven the way a person drives it: the real `zonus` binary, its real windows, the OS's
pointer and keys, the platform's file panels and alerts. They complement the in-process GUI tests
(`crates/zonus/src/gui_tests*.rs`, which run in `cargo test` against a test host): those prove the
app's own path through its actions; these prove what only the real thing has -- winit, the
accessibility tree, the platform's dialogs, focus, real windows and real timing.

**They run on request only** -- never from `cargo test`, never in CI. They take the mouse and the
keyboard for the whole run.

## Running

```bash
rs/scripts/gui-tests.sh                        # every suite (slow tests left out)
rs/scripts/gui-tests.sh mixer tracks           # two suites
rs/scripts/gui-tests.sh mixer.a_fader_drag_sets_the_gain   # one test
rs/scripts/gui-tests.sh 'clips.*fade*'         # a glob over suite.test
rs/scripts/gui-tests.sh -k undo                # every id containing "undo"
rs/scripts/gui-tests.sh --slow                 # the slow ones too (recording, long playback)
rs/scripts/gui-tests.sh --build mixer          # rs/scripts/build.sh first, then the suite
rs/scripts/gui-tests.sh --list                 # what there is
rs/scripts/gui-tests.sh --coverage             # docs/rust-parity.md's rows and the tests on each
rs/scripts/gui-tests.sh -x ...                 # stop at the first failure
```

The app is `target/dist/release/Zonus.app` (what `scripts/build.sh` makes); `--app PATH` or
`ZONUS_GUI_TEST_APP` names another. The corpus projects come from `ZONUS_ORACLE_CORPUS` or
the folder `zonus-oracle-corpus-4/2026-10-19` beside the repository; a test that needs a missing one is skipped.

The feature list `docs/rust-parity.md` is not part of the public repository; only `--coverage` reads it.

Before a run:

- **macOS only** for now (the Accessibility API and CGEvent; Linux would need AT-SPI and XTest).
- The terminal needs the **Accessibility** permission (System Settings > Privacy & Security), and
  **Screen Recording** for the failure screenshots.
- The screen unlocked (a locked Mac draws no windows; the run refuses to start when the window
  server says it is locked); **leave the mouse and the keyboard alone** until the run ends. A moved mouse
  looks exactly like a click the app ignored.
- The keys are sent by position, and letters sit where a US layout has them on the usual Latin
  layouts (the Slovak QWERTY too); digits and punctuation do not, so a test reaches those commands
  through their menus.
- Tests play audio through the default output device.

Each test starts its own app with its own settings folder (`ZONUS_SETTINGS_DIR`; the settings the
two apps share are never touched) and works on copies in its own folder. Output goes to
`rs/target/gui-tests/<time>/<suite>/<test>/`; a failed test leaves there a screenshot of the app's
window, the probe's `state.json`, `scene.json` and `graph.json`, the AX tree and the app's log.

## How a test sees the app

- **The accessibility tree** (`zonusctl tree`, `App.ax()`): the menus, toolbars, panels and dialogs
  by role and name, as VoiceOver reads them. Slow: each element is a round trip to the app's run
  loop (about 30 ms while the app ticks), so a whole tree takes about three seconds.
- **The probe** (`ZONUS_TEST_PROBE=<socket>`, `crates/zonus/src/gui_probe.rs`): read-only answers
  from inside the app, in milliseconds -- `state` (project, transport, selection, shown panels,
  windows), `scene` (the screen rectangles of the arrangement's tracks, header controls and clips,
  and of the mixer's strips and their controls) and `graph` (the box graph as `project.json` has it).
  The arrangement and the mixer are painted, not in the AX tree, so the probe is how a test finds
  where to point. Off unless the variable is set.
- **Input** always goes through the OS: AXPress on a named element, or CGEvent clicks, drags, wheel
  and keys at screen points (`zonusctl`).

**Don't ask the probe while a platform dialog is up** (a file panel, an alert): the loop is inside
the dialog's modal run loop, so the request waits until the dialog is answered and times out.
`App.choose_path` and `App.answer_alert` read only the AX tree. (Until zonus-ui v0.35.0 such a wake
panicked the app inside winit -- "tried to handle event while another event is currently being
handled" -- the probe's and any other thread's, the MIDI input's too; zonus-ui's patched
`winit-appkit` now keeps the wake for after the dialog, `vendor/README.md` there.)

## Writing a test

A suite is `suites/<area>.py`; a test is a function taking the app, registered with `@test`:

```python
from harness import inside, test

@test(project="audio-plain.zproj", covers=["Move & trim"])
def a_clip_dragged_moves_and_one_undo_takes_it_back(app):
    """A clip dragged 80 px later starts later; ⌘Z puts it back in one step."""
    c = app.clip("A2")
    before = app.props(c["id"])["startSec"]
    a = inside(c["rect"], 0.5, 0.85)
    app.drag(a, (a[0] + 80, a[1]))
    app.wait(lambda: app.props(c["id"])["startSec"] > before, "A2 moved later")
    app.key("cmd+z")
    app.wait(lambda: app.props(c["id"])["startSec"] == before, "undo put it back")
```

- `project=` a corpus project copied into the test's folder and opened at launch, or a function of
  the folder returning a path (a generated project); `settings=` files for the settings folder;
  `covers=` the **exact** feature names of `docs/rust-parity.md` it exercises (`--coverage` checks
  them); `slow=True` leaves it out of a default run.
- Enter through what a person uses -- the menu, the button, the key, the pointer on the thing -- and
  check the outcome where it lives: the graph (`app.props(id)`, `app.boxes("Track")`), the
  transport (`app.transport()`), the file written, the window shown.
- **Wait for what you expect, never for a fixed time**: `app.wait(test, "what")`, `until`.
- Assertions carry their data: say what was seen and what was expected.
- The docstring's first line is the test's description in `--list`.

`App` in short (`harness/app.py`):

| | |
|---|---|
| state | `state()`, `scene()`, `graph()`, `boxes(type)`, `box(id)`, `props(id)`, `transport()`, `track_boxes()`, `track_box(name)` |
| painted things | `tracks()`, `track(name)` (`header`, `lane`, `slots.{mute,solo,arm,monitor,fader,pan,fx,...}`), `clips()`, `clip(name)` (`rect`), `strips()`, `strip(name)` (`fader`, `mute`, `solo`, `pan`, `inserts`, ...) |
| AX | `ax()`, `find(role, name, value)`, `wait_for(...)`, `gone(...)`, `press(role, name)`, `button(name)`, `readout(prefix)`, `menu("File", "Save")`, `menu_items()`, `context_menu(x, y, *items)` |
| input | `click`, `right_click`, `double_click`, `modclick(x, y, "cmd,shift")`, `drag(a, b, mods=)`, `move`, `scroll`, `click_rect(rect, fx, fy)`, `key("cmd+z")`, `type(text)` |
| AX | `pick(name or predicate)` (an item of the menu open now), `focused_field()` |
| arrangement | `snap_off()`, `header_point(track)` (a point on a header clear of its controls) |
| dialogs | `choose_path(path)` (open or save panel; `wait_closed=False` when an alert follows), `go_to_folder(path)`, `answer_alert(button)` |
| checks | `wait(test, what, timeout)` |

Fixtures (`harness/fixtures.py`): `corpus_copy`, `sine_wav`, `midi_file`, `saved_boxes(bundle,
type)`, `dock_layout(mixer=, routing=)` (a `ui.json` with a taller mixer, for `settings=`), `Skip`.
The tempo map (`harness/tempo.py`): `seconds_at_beat`, `beat_at_seconds`, `span_px(app, start,
length)` -- the arrangement draws beats, so seconds become pixels through the tempo map.

Things the app does that a test must know:

- `graph()` leaves out null properties: undoing the first write of a key leaves it null, and the
  app reads that as the key's default.
- A plain click on a clip also locates the playhead there: select first, then locate.
- Toggles (Bypass, Dry, Mute, Devices...) are `AXCheckBox`, not `AXButton`.
- A tab that does not fit its strip is not in the AX tree: it is behind "More tabs".
- The menu bar belongs to the main window: choosing from it brings the main window forward.
- A failed test's dump asks the probe only when no platform dialog is up.

## The rule

Every new feature, and every feature ported to Rust, gets a GUI test here in the same piece of work:
at least one test that reaches it the way a person does and checks what it did, with `covers=` naming
its row in `docs/rust-parity.md`. A defect found by hand gets a test that fails before the fix.
