//! The test probe: what the GUI tests over the real app (`rs/gui-tests/`) read of it. Off unless
//! `ZONUS_TEST_PROBE=<socket path>` is set; then a thread listens on that Unix socket, one request
//! a line, and the loop answers each on its own thread (woken, never polled), one JSON line back.
//!
//! The probe only reads. The tests drive the app the way a person does, through the OS's pointer
//! and keys and the accessibility API; the probe tells them what the AX tree cannot -- where the
//! painted things are (tracks, clips, mixer strips) and what the project and the transport are now.
//!
//! ```text
//! ping    pong
//! state   the project, the transport, the selection, the layout, the windows, the meters' levels
//! scene   the screen rectangles (logical points, top-left origin) of the arrangement, the mixer
//!         the FX panel's blocks and badges, and the piano roll's notes and velocity handles
//! graph   the box graph as project.json holds it
//! ```

use std::collections::VecDeque;
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
#[cfg(unix)]
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use zonus_app_core::dock_layout as panels;
use zonus_app_core::geometry::Rect;
use zonus_app_core::piano_roll_scene::{LaneMark, scene as piano_roll_scene};
use zonus_app_core::track_slots::Slot;
use zonus_box::json::{self, Spacing};
use zonus_box::{Object, Uuid, Value, uuid_to_string};
use zonus_ui::{Ui, WidgetId, WindowKey};
use zonus_ui_winit::LoopWaker;

use super::ZonusApp;

type Request = (String, Sender<String>);

/// The requests waiting for the loop.
pub(crate) struct Probe {
    queue: Arc<Mutex<VecDeque<Request>>>,
}

impl Probe {
    /// The probe on the socket `ZONUS_TEST_PROBE` names, or None when it is not set.
    pub(crate) fn from_env(waker: LoopWaker) -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("ZONUS_TEST_PROBE")?);
        Self::listen(path, waker)
            .map_err(|e| eprintln!("zonus: the test probe did not start: {e}"))
            .ok()
    }

    #[cfg(unix)]
    fn listen(path: PathBuf, waker: LoopWaker) -> std::io::Result<Self> {
        use std::os::unix::net::UnixListener;
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        let queue: Arc<Mutex<VecDeque<Request>>> = Arc::default();
        let q = queue.clone();
        std::thread::Builder::new()
            .name("zonus-test-probe".into())
            .spawn(move || {
                for stream in listener.incoming().filter_map(Result::ok) {
                    let (q, waker) = (q.clone(), waker.clone());
                    std::thread::spawn(move || {
                        let Ok(mut out) = stream.try_clone() else {
                            return;
                        };
                        for line in BufReader::new(stream).lines().map_while(Result::ok) {
                            let (tx, rx) = channel();
                            q.lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push_back((line, tx));
                            waker.wake();
                            // A modal dialog holds the loop: the test hears nothing, not a hang.
                            let answer =
                                rx.recv_timeout(Duration::from_secs(10))
                                    .unwrap_or_else(|_| {
                                        r#"{"error":"the loop did not answer"}"#.into()
                                    });
                            if writeln!(out, "{answer}").is_err() {
                                return;
                            }
                        }
                    });
                }
            })?;
        Ok(Self { queue })
    }

    #[cfg(not(unix))]
    fn listen(_path: PathBuf, _waker: LoopWaker) -> std::io::Result<Self> {
        Err(std::io::Error::other("only on Unix"))
    }

    /// Everything asked since the last time, in order.
    pub(crate) fn take(&self) -> Vec<Request> {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

fn id(u: Uuid) -> Value {
    uuid_to_string(u).into()
}

fn ids(list: &[Uuid]) -> Value {
    Value::from(list.iter().map(|u| id(*u)).collect::<Vec<_>>())
}

fn rect4(x: f32, y: f32, w: f32, h: f32) -> Value {
    Value::from(vec![x.into(), y.into(), w.into(), h.into()])
}

/// Where a widget's window content sits on the screen, and the widget's own rectangle in it.
struct Placed {
    origin: (f32, f32),
    rect: zonus_ui::Rect,
}

fn placed(ui: &Ui, win: WindowKey, widget: WidgetId) -> Option<Placed> {
    let at = ui.window_position(win)?;
    Some(Placed {
        origin: (at.x, at.y),
        rect: ui.rect(widget)?,
    })
}

impl Placed {
    fn whole(&self) -> Value {
        let r = self.rect;
        rect4(self.origin.0 + r.x, self.origin.1 + r.y, r.w, r.h)
    }
    /// A rectangle in the widget's own coordinates, on the screen.
    fn inner(&self, x: f32, y: f32, w: f32, h: f32) -> Value {
        rect4(
            self.origin.0 + self.rect.x + x,
            self.origin.1 + self.rect.y + y,
            w,
            h,
        )
    }
    fn int(&self, r: Rect) -> Value {
        self.inner(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
    }
}

const SLOTS: [(Slot, &str); 15] = [
    (Slot::Name, "name"),
    (Slot::Monitor, "monitor"),
    (Slot::Arm, "arm"),
    (Slot::Mute, "mute"),
    (Slot::Solo, "solo"),
    (Slot::Fx, "fx"),
    (Slot::SendsReceives, "sends_receives"),
    (Slot::Input, "input"),
    (Slot::Output, "output"),
    (Slot::Vca, "vca"),
    (Slot::Pan, "pan"),
    (Slot::Fader, "fader"),
    (Slot::Phase, "phase"),
    (Slot::PanValue, "pan_value"),
    (Slot::GainValue, "gain_value"),
];

const PANELS: [&str; 12] = [
    panels::ARRANGEMENT,
    panels::MIXER,
    panels::FX,
    panels::ROUTING,
    panels::TEMPO_TABLE,
    panels::SEND_MATRIX,
    panels::INSPECTOR,
    panels::BROWSER,
    panels::PIANO_ROLL,
    panels::EVENT_LIST,
    panels::MIDI_KEYBOARD,
    "toolbar:main",
];

impl ZonusApp {
    /// Every waiting request answered.
    pub(crate) fn answer_probe(&mut self, ui: &Ui) {
        let Some(requests) = self.probe.as_ref().map(Probe::take) else {
            return;
        };
        for (request, reply) in requests {
            let answer = match request.trim() {
                "ping" => "\"pong\"".into(),
                "state" => json::to_string(&self.probe_state(ui), Spacing::Compact),
                "scene" => json::to_string(&self.probe_scene(ui), Spacing::Compact),
                "graph" => {
                    json::to_string(&self.session.project.graph().to_value(), Spacing::Compact)
                }
                other => format!(r#"{{"error":"unknown request {other:?}"}}"#),
            };
            let _ = reply.send(answer);
        }
    }

    pub(super) fn probe_state(&self, ui: &Ui) -> Value {
        let t = self.audio.transport();
        let rate = t.sample_rate().max(1.0);
        let secs = |s: i64| s as f64 / rate;
        let transport = Object::new()
            .with("playing", t.is_playing())
            .with("paused", t.is_paused())
            .with("recording", t.is_recording())
            .with("position", t.position_seconds())
            .with("tempo", t.tempo())
            .with("loop", t.is_loop_enabled())
            .with("loop_start", secs(t.loop_start()))
            .with("loop_end", secs(t.loop_end()))
            .with("punch", t.is_punch_enabled())
            .with("punch_in", secs(t.punch_in()))
            .with("punch_out", secs(t.punch_out()));
        let project = &self.session.project;
        let tracks: Vec<Value> = project.tracks().into_iter().map(id).collect();
        // The metering state, as the meters draw from it: per channel the smoothed bar and the held
        // peak (the read-out), linear.
        let levels = |lv: &zonus_app_core::metering_state::ChannelLevels| -> Value {
            let ch = &lv.ch[..lv.num_channels.min(lv.ch.len())];
            Object::new()
                .with(
                    "bar",
                    Value::from(ch.iter().map(|m| m.bar.into()).collect::<Vec<Value>>()),
                )
                .with(
                    "peak",
                    Value::from(ch.iter().map(|m| m.peak.into()).collect::<Vec<Value>>()),
                )
                .into()
        };
        let meters = Object::new()
            .with("input", levels(self.metering.input()))
            .with("output", levels(self.metering.output()))
            .with(
                "tracks",
                project.tracks().into_iter().fold(Object::new(), |o, t| {
                    o.with(uuid_to_string(t).as_str(), levels(self.metering.track(t)))
                }),
            );
        let view = Object::new()
            .with("selected_tracks", ids(self.view.selected_tracks()))
            .with("selected_clips", ids(self.view.selected_clips()))
            .with("snap", self.view.is_snap_enabled())
            .with("pixels_per_beat", self.view.pixels_per_beat());
        let shown: Vec<Value> = PANELS
            .iter()
            .filter(|p| self.model.layout.is_shown(p))
            .map(|p| (*p).into())
            .collect();
        let windows: Vec<Value> = ui
            .windows()
            .map(|w| {
                let at = ui.window_position(w).unwrap_or_default();
                let size = ui.window_size(w).unwrap_or_default();
                let layout = self
                    .views
                    .iter()
                    .find(|(k, _)| *k == w)
                    .map(|(_, v)| Value::from(v.window.as_str()))
                    .unwrap_or(Value::Void);
                Object::new()
                    .with("layout", layout)
                    .with("rect", rect4(at.x, at.y, size.w, size.h))
                    .into()
            })
            .collect();
        Object::new()
            .with("title", self.title_shown.as_str())
            .with("name", self.session.name())
            .with(
                "path",
                self.session
                    .save_path()
                    .map(|(p, _)| Value::from(p.to_string_lossy().as_ref()))
                    .unwrap_or(Value::Void),
            )
            .with("dirty", self.session.is_dirty())
            .with("sample_rate", rate)
            .with("can_undo", project.graph().can_undo())
            .with("can_redo", project.graph().can_redo())
            .with("tracks", Value::from(tracks))
            .with("transport", transport)
            .with("view", view)
            .with("meters", meters)
            .with("shown", Value::from(shown))
            .with("windows", Value::from(windows))
            .into()
    }

    pub(super) fn probe_scene(&mut self, ui: &Ui) -> Value {
        let mut scene = Object::new();
        let arrangement = self
            .views
            .iter()
            .find_map(|(w, v)| v.arrangement.as_ref().map(|a| (*w, a)))
            .map(|(w, a)| (w, a.ruler, a.headers, a.lanes, a.tempo, a.markers));
        if let Some((win, ruler, headers, lanes, tempo, markers)) = arrangement
            && let (Some(h), Some(l)) = (placed(ui, win, headers), placed(ui, win, lanes))
        {
            let headers_scene = self.arrangement.headers(&self.view);
            let rows: Vec<Value> = headers_scene
                .rows
                .iter()
                .map(|r| {
                    let mut slots = Object::new();
                    for (s, name) in SLOTS {
                        let rr = r.slots.get(s);
                        if rr.w > 0 && rr.h > 0 {
                            slots = slots.with(
                                name,
                                h.inner(rr.x as f32, rr.y as f32, rr.w as f32, rr.h as f32),
                            );
                        }
                    }
                    Object::new()
                        .with("id", id(r.id))
                        .with("name", r.name.as_str())
                        .with("header", h.inner(0.0, r.y, h.rect.w, r.height))
                        .with("lane", l.inner(0.0, r.y, l.rect.w, r.height))
                        .with("selected", r.selected)
                        .with("folder", r.folder.is_some())
                        .with("small", r.small)
                        .with("silenced", r.silenced)
                        .with("slots", slots)
                        .into()
                })
                .collect();
            let add = headers_scene
                .add_button
                .map(|(x, y, w, hh)| h.inner(x, y, w, hh))
                .unwrap_or(Value::Void);
            let lanes_scene = self
                .arrangement
                .lanes_scene(&self.session.project, &self.view);
            let clips: Vec<Value> = lanes_scene
                .clips
                .iter()
                .map(|c| {
                    Object::new()
                        .with("id", id(c.id))
                        .with("name", c.name.as_str())
                        .with("kind", format!("{:?}", c.kind))
                        .with("rect", l.inner(c.x, c.y, c.w, c.h))
                        .with("selected", c.selected)
                        .with("muted", c.muted)
                        .into()
                })
                .collect();
            let frozen: Vec<Value> = (lanes_scene.frozen.iter())
                .map(|f| {
                    Object::new()
                        .with("name", f.name.as_str())
                        .with("rect", l.inner(f.x, f.y, f.w, f.h))
                        .with("folded", f.folded as i64)
                        .with("muted", f.muted)
                        .into()
                })
                .collect();
            let whole = |w: WidgetId| placed(ui, win, w).map(|p| p.whole()).unwrap_or(Value::Void);
            scene = scene.with(
                "arrangement",
                Object::new()
                    .with("ruler", whole(ruler))
                    .with("headers", h.whole())
                    .with("lanes", l.whole())
                    .with("tempo", whole(tempo))
                    .with("markers", markers.map(whole).unwrap_or(Value::Void))
                    .with("add_button", add)
                    .with("tracks", Value::from(rows))
                    .with("clips", Value::from(clips))
                    .with("frozen", Value::from(frozen)),
            );
        }
        let mixer = self
            .views
            .iter()
            .find_map(|(w, v)| v.mixer.as_ref().map(|m| (*w, m.view)));
        if let Some((win, view)) = mixer
            && let Some(m) = placed(ui, win, view)
        {
            let drawn = (self.mixer).scene(
                &self.view,
                &self.metering,
                zonus_app_core::meter_style::MeterConfig::default(),
                None,
            );
            let silenced = |t| drawn.strips.iter().any(|d| d.id == t && d.silenced);
            let strips: Vec<Value> = self
                .mixer
                .placed()
                .into_iter()
                .map(|(s, r)| {
                    let [monitor, arm, mute, solo] = r.buttons;
                    Object::new()
                        .with("id", id(s.id))
                        .with("name", s.name.as_str())
                        .with("master", s.master)
                        .with("vca", s.vca)
                        .with("silenced", silenced(s.id))
                        .with("strip", m.int(r.strip))
                        .with("name_rect", m.int(r.name))
                        .with("pan", m.int(r.pan))
                        .with("width", m.int(r.width))
                        .with("fx", m.int(r.fx))
                        .with("monitor", m.int(monitor))
                        .with("arm", m.int(arm))
                        .with("mute", m.int(mute))
                        .with("solo", m.int(solo))
                        .with("sends_pad", m.int(r.sends_pad))
                        .with("receives_pad", m.int(r.receives_pad))
                        .with("in_pad", m.int(r.in_pad))
                        .with("out_pad", m.int(r.out_pad))
                        .with("fader", m.int(r.fader))
                        .with("readouts", m.int(r.readouts))
                        .with(
                            "inserts",
                            Value::from(r.inserts.iter().map(|i| m.int(*i)).collect::<Vec<_>>()),
                        )
                        .with(
                            "sends",
                            Value::from(r.sends.iter().map(|i| m.int(*i)).collect::<Vec<_>>()),
                        )
                        .into()
                })
                .collect();
            scene = scene.with(
                "mixer",
                Object::new()
                    .with("rect", m.whole())
                    .with("strips", Value::from(strips)),
            );
        }
        // The docked FX panel's graph: each block and where its four badges are drawn, so a test
        // can point at a badge as a person does (the panel's own layout puts them 13 x 12 px).
        let fx = self
            .views
            .iter()
            .find_map(|(w, v)| v.fx.as_ref().map(|p| (*w, p.graph())));
        if let Some((win, graph)) = fx
            && let Some(g) = placed(ui, win, graph)
        {
            let blocks: Vec<Value> = self
                .fx
                .panel
                .scene(&self.session.project)
                .graph
                .blocks
                .iter()
                .map(|b| {
                    let badges = zonus_app_core::fx_graph_layout::badges(b.bounds);
                    Object::new()
                        .with("device", id(b.device))
                        .with("name", b.name.as_str())
                        .with("rect", g.int(b.bounds))
                        .with("stand_in", b.missing.is_some())
                        .with("dry", g.int(badges.dry))
                        .with("solo", g.int(badges.solo))
                        .with("mute", g.int(badges.mute))
                        .with("bypass", g.int(badges.bypass))
                        .into()
                })
                .collect();
            scene = scene.with(
                "fx",
                Object::new()
                    .with("rect", g.whole())
                    .with("blocks", Value::from(blocks)),
            );
        }
        if let Some(roll) = self.probe_piano_roll(ui) {
            scene = scene.with("piano_roll", roll);
        }
        scene.into()
    }

    fn probe_piano_roll(&self, ui: &Ui) -> Option<Object> {
        let win = self.main_view()?;
        let (window, view) = &self.views[win];
        let p = placed(ui, *window, view.piano_roll.as_ref()?.view)?;
        let scene = piano_roll_scene(&self.piano_roll.roll);
        let notes: Vec<Value> = scene
            .notes
            .iter()
            .map(|n| {
                let r = n.rect;
                Object::new()
                    .with("index", n.index as i64)
                    .with("rect", p.inner(r.x, r.y, r.w, r.h))
                    .into()
            })
            .collect();
        let handles: Vec<Value> = scene
            .lane_marks
            .iter()
            .filter_map(|m| match m {
                LaneMark::Velocity(m) => Some(
                    Object::new()
                        .with("index", m.note as i64)
                        .with("x", p.origin.0 + p.rect.x + m.x)
                        .with("y", p.origin.1 + p.rect.y + m.y)
                        .with("selected", m.picked)
                        .into(),
                ),
                LaneMark::Point { .. } => None,
            })
            .collect();
        Some(
            Object::new()
                .with("notes", notes)
                .with("velocity_handles", handles),
        )
    }
}
