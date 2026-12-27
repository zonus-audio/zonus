//! An `ImportedSession` into a Zonus project: the half every importer shares (`toGraph` of the
//! C++ `SessionImport`).
//!
//! `to_graph` builds a fresh box graph off to one side and lists the media it needs; the caller
//! swaps it in with `Project::load_graph_from_value`, the same call a bundle load uses. Reading the
//! media, binding it to the clips and trimming the takes to their windows need the audio and are the
//! runtime's (P2); `Build` carries what they need.

use std::collections::BTreeMap;

use zonus_box::{BoxGraph, Object, Uuid, Value, uuid_to_string};

use super::session::{self, Clip, FxFormat, ImportedFx, ImportedSession, MidiEventKind, Track};
use crate::automation_curve::LINEAR;
use crate::boxtime;
use crate::bus_layout::{LogicalBus, bus_layout_to_value};
use crate::marker_list::MarkerList;
use crate::meter_map::MeterMap;
use crate::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use crate::midi_clip_io;
use crate::plugin::PluginRef;
use crate::project::{SendChannels, has_same_send, make_send};
use crate::schema::{self, ClipSpec, TakeSpec, key, types};
use crate::tempo_map::{DEFAULT_BPM, TempoMap, beats_to_ticks};
use crate::time::TimeConv;
use crate::timeline::{Comp, CompSegment, MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS, Marker};

const FALLBACK_SAMPLE_RATE: f64 = 48000.0;

/// One media file and every clip or take box waiting for it, so a file used forty times is read
/// once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaRequest {
    pub file: String,
    pub clip_boxes: Vec<Uuid>,
}

/// A take's intended window, applied once its source length is known (all in samples).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakeWindow {
    pub take: Uuid,
    /// The comp group's.
    pub region_start: i64,
    /// Where the take sits on the timeline.
    pub position: i64,
    /// Into its source.
    pub offset: i64,
    /// How much of it is visible.
    pub length: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Build {
    /// Ready for `Project::load_graph_from_value`.
    pub graph: Value,
    /// In first-use order.
    pub media: Vec<MediaRequest>,
    /// Empty unless the session had comps.
    pub takes: Vec<TakeWindow>,
    /// Clip and take boxes whose downmix is the source DAW's first-pair kind.
    pub first_pair_downmixes: Vec<Uuid>,
    /// What the import approximated or left behind, for the person: the session's report, with
    /// what `to_graph_importing_fx` did with the FX chains in place of the line saying they were not
    /// imported.
    pub report: Vec<String>,
}

/// What an imported plug-in is on this machine, if anything (the app's look-up over its scan).
pub type FxResolver<'a> = &'a dyn Fn(&ImportedFx) -> Option<PluginRef>;

/// The FX the chains brought in: found on this machine, and not (placeholders, by name).
#[derive(Default)]
struct FxTally {
    found: usize,
    placeholders: Vec<String>,
}

struct Builder {
    g: BoxGraph,
    tc: TimeConv,
    sr: f64,
    out: Build,
    media_by_path: BTreeMap<String, usize>,
}

impl Builder {
    fn to_samples(&self, seconds: f64) -> i64 {
        (seconds.max(0.0) * self.sr).round() as i64
    }

    fn add_media(&mut self, path: &str, b: Uuid) {
        if path.is_empty() {
            return;
        }
        match self.media_by_path.get(path) {
            Some(&i) => self.out.media[i].clip_boxes.push(b),
            None => {
                self.media_by_path
                    .insert(path.to_string(), self.out.media.len());
                self.out.media.push(MediaRequest {
                    file: path.to_string(),
                    clip_boxes: vec![b],
                });
            }
        }
    }

    /// Which of its source's channels a clip or take plays; absent for the source as it is.
    fn set_channel_mode(&mut self, b: Uuid, clip: &Clip) {
        if clip.channel_mode != 0 {
            self.g.set(b, key::CHANNEL_MODE, clip.channel_mode);
            self.g.set(b, key::CHANNEL_INDEX, clip.channel_index.max(0));
        }
    }

    fn root_settings(&mut self, root: Uuid, s: &ImportedSession) {
        let g = &mut self.g;
        // Through the map types, so the lists are sorted and anchored as an edit would leave them.
        if !s.tempo_points.is_empty() {
            let map = TempoMap::new(s.tempo_points.clone());
            g.set(
                root,
                key::TEMPO_POINTS,
                schema::tempo_points_to_value(map.points()),
            );
        }
        if !s.meter_points.is_empty() {
            let map = MeterMap::new(s.meter_points.clone());
            g.set(
                root,
                key::METER_POINTS,
                schema::meter_points_to_value(map.points()),
            );
        }
        let markers: Vec<Marker> = s
            .markers
            .iter()
            .map(|m| Marker {
                start: self.to_samples(m.start),
                length: self.to_samples(m.length),
                name: m.name.clone(),
                colour: m.colour,
            })
            .collect();
        let g = &mut self.g;
        let list = MarkerList::new(markers);
        g.set(
            root,
            key::MARKERS,
            schema::markers_to_value(&self.tc, list.markers()),
        );

        // The busses the hardware sends name, unbound: the channels are per machine.
        if !s.output_buses.is_empty() {
            let layout: Vec<LogicalBus> = s
                .output_buses
                .iter()
                .map(|b| LogicalBus {
                    name: b.name.clone(),
                    width: b.width.clamp(1, MAX_TRACK_CHANNELS),
                })
                .collect();
            g.set(root, key::OUTPUT_BUS_LAYOUT, bus_layout_to_value(&layout));
        }
        if !s.master_output_bus.is_empty() {
            g.set(root, key::MASTER_OUTPUT_BUS, s.master_output_bus.as_str());
        }
        // The session's click as per-project overrides, each only where the session stated it.
        let m = &s.metronome;
        if let Some(v) = m.downbeat_level {
            g.set(
                root,
                key::METRONOME_DOWNBEAT_LEVEL,
                f64::from(v.clamp(0.0, 2.0)),
            );
        }
        if let Some(v) = m.beat_level {
            g.set(
                root,
                key::METRONOME_BEAT_LEVEL,
                f64::from(v.clamp(0.0, 2.0)),
            );
        }
        if let Some(v) = m.downbeat_hz {
            g.set(root, key::METRONOME_DOWNBEAT_HZ, v.clamp(20.0, 12000.0));
        }
        if let Some(v) = m.beat_hz {
            g.set(root, key::METRONOME_BEAT_HZ, v.clamp(20.0, 12000.0));
        }
        if let Some(v) = m.tone_ms {
            g.set(root, key::METRONOME_TONE_MS, v.clamp(1, 500));
        }
        // The source's nominal rate is a fact about the project; times used the audio's rate.
        if s.sample_rate > 0.0 {
            g.set(root, key::SAMPLE_RATE, s.sample_rate);
        }
    }

    fn track_settings(&mut self, b: Uuid, i: usize, track: &Track, boxes: &[Uuid]) {
        let g = &mut self.g;
        g.set(b, key::GAIN, track.gain.max(0.0));
        g.set(b, key::PAN, track.pan.clamp(-1.0, 1.0));
        g.set(b, key::MUTED, track.muted);
        g.set(b, key::SOLOED, track.soloed);
        g.set(b, key::SOLO_SAFE, track.solo_safe);
        g.set(b, key::PHASE_INVERT, track.phase_invert);
        g.set(b, key::MASTER_SEND, track.master_send);
        g.set(b, key::FOLDER_COLLAPSE, track.folder_collapse.clamp(0, 2));
        if track.height_px > 0 {
            g.set(b, key::HEIGHT_PX, track.height_px);
        }
        if track.colour != 0 {
            g.set(b, key::COLOUR, track.colour as i32);
        }
        if track.parent >= 0 && (track.parent as usize) < boxes.len() && track.parent as usize != i
        {
            g.set(b, key::PARENT, uuid_to_string(boxes[track.parent as usize]));
        }
        if track.channels != MIN_TRACK_CHANNELS {
            g.set(
                b,
                key::CHANNELS,
                track.channels.clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS),
            );
        }
        if track.parent_channel > 0 {
            g.set(b, key::PARENT_CHANNEL, track.parent_channel);
        }
        if track.parent_count > 0 {
            g.set(b, key::PARENT_COUNT, track.parent_count);
        }

        // Sends: the same target with the same channels is one send, as `add_send` keeps it.
        let mut sends: Vec<Value> = Vec::new();
        for send in &track.sends {
            let t = send.target_track;
            if t < 0 || t as usize >= boxes.len() || t as usize == i {
                continue;
            }
            let target = uuid_to_string(boxes[t as usize]);
            let ch = SendChannels {
                src_first: send.src_first,
                src_count: send.src_count,
                dst_first: send.dst_first,
            };
            if !has_same_send(&sends, "target", &target, ch) {
                sends.push(make_send(
                    "target",
                    &target,
                    send.gain.into(),
                    send.pan.clamp(-1.0, 1.0).into(),
                    send.tap,
                    (send.muted, send.phase_invert),
                    ch,
                ));
            }
        }
        if !sends.is_empty() {
            g.set(b, key::SENDS, sends);
        }
        let mut hw: Vec<Value> = Vec::new();
        for send in &track.hw_sends {
            if send.bus.is_empty() {
                continue;
            }
            let ch = SendChannels {
                src_first: send.src_first,
                src_count: send.src_count,
                dst_first: 0,
            };
            if !has_same_send(&hw, "bus", &send.bus, ch) {
                hw.push(make_send(
                    "bus",
                    &send.bus,
                    send.gain.into(),
                    send.pan.clamp(-1.0, 1.0).into(),
                    send.tap,
                    (send.muted, send.phase_invert),
                    ch,
                ));
            }
        }
        if !hw.is_empty() {
            g.set(b, key::HW_SENDS, hw);
        }
    }

    /// MIDI clips: musical on both sides, so beats multiply into ticks and never pass seconds.
    fn midi_clips(&mut self, b: Uuid, track: &Track) {
        for midi in &track.midi_clips {
            if midi.notes.is_empty() && midi.events.is_empty() {
                continue;
            }
            let mut built = MidiClip::default();
            built.name = midi.name.clone();
            built.timeline_start_tick = beats_to_ticks(midi.start_beat);
            built.window_offset_tick = beats_to_ticks(midi.window_offset_beats);
            built.window_length_ticks = beats_to_ticks(midi.length_beats).max(1);
            built.loop_length_ticks = beats_to_ticks(midi.loop_length_beats).max(0);
            built.muted = midi.muted;
            for n in &midi.notes {
                built.add_note(Note {
                    start_tick: beats_to_ticks(n.start_beat),
                    length_ticks: beats_to_ticks(n.length_beats).max(1),
                    note_number: n.note.clamp(0, 127),
                    velocity: n.velocity.clamp(1, 127),
                    channel: n.channel.clamp(1, 16),
                });
            }
            for e in &midi.events {
                built.add_event(ClipEvent {
                    tick: beats_to_ticks(e.start_beat),
                    kind: match e.kind {
                        MidiEventKind::Controller => EventType::Controller,
                        MidiEventKind::PitchBend => EventType::PitchBend,
                        MidiEventKind::ProgramChange => EventType::ProgramChange,
                        MidiEventKind::ChannelPressure => EventType::ChannelPressure,
                        MidiEventKind::PolyPressure => EventType::PolyPressure,
                    },
                    channel: e.channel.clamp(1, 16),
                    a: e.a,
                    b: e.b,
                });
            }
            let id = self.g.create_box(types::MIDI_CLIP);
            midi_clip_io::write(&mut self.g, id, &built);
            schema::append_child(&mut self.g, b, key::MIDI_CLIPS, id);
        }
    }

    /// Automation lanes, children of the track they drive; the points already speak seconds.
    fn envelopes(&mut self, b: Uuid, track: &Track) {
        for env in track.envelopes.iter().filter(|e| !e.points.is_empty()) {
            let lane = schema::add_automation_lane_raw(&mut self.g, b, &env.key);
            if !env.enabled {
                self.g.set(lane, key::AUTO_ENABLED, false); // absent is on
            }
            let pts: Vec<Value> = env
                .points
                .iter()
                .map(|p| {
                    let mut o = Object::new().with("posSec", p.time).with("value", p.value);
                    if p.shape != LINEAR {
                        o = o.with("curve", p.shape);
                    }
                    if p.tension.abs() > 1.0e-9 {
                        o = o.with("tension", p.tension);
                    }
                    o.into()
                })
                .collect();
            self.g.set(lane, key::AUTO_POINTS, pts);
        }
    }

    /// The region a comped track's takes hang off, and its comps: every one, not only the audible.
    fn comp_group(&mut self, b: Uuid, track: &Track) -> Option<(Uuid, i64)> {
        let comp = track.comp.as_ref()?;
        let (mut from, mut to) = (f64::MAX, f64::MIN);
        for c in track.clips.iter().filter(|c| c.lane >= 0 && c.length > 0.0) {
            from = from.min(c.position);
            to = to.max(c.position + c.length);
        }
        for s in comp.variants.iter().flat_map(|v| &v.segments) {
            from = from.min(s.start);
            to = to.max(s.end);
        }
        if to <= from {
            return None;
        }
        Some(self.add_comps(b, comp, from, to - from))
    }

    /// A comp group from `from` seconds, `length` long, with every comp of `comp`: the group and its
    /// start in samples.
    fn add_comps(&mut self, b: Uuid, comp: &session::Comp, from: f64, length: f64) -> (Uuid, i64) {
        // Per comp here, per segment there: the longest, so a 10 ms join never becomes 6.
        let xfade = comp
            .variants
            .iter()
            .flat_map(|v| &v.segments)
            .fold(0.0_f64, |x, s| x.max(s.fade_in).max(s.fade_out));
        let region_start = self.to_samples(from);
        let length = self.to_samples(length);
        let xfade_samples = self.to_samples(xfade);
        let cg = schema::add_comp_group(
            &mut self.g,
            b,
            &self.tc,
            region_start,
            length,
            xfade_samples,
        );
        let comps: Vec<Comp> = comp
            .variants
            .iter()
            .map(|v| Comp {
                name: v.name.clone(),
                xfade: xfade_samples,
                segments: v
                    .segments
                    .iter()
                    .map(|s| CompSegment {
                        from: self.to_samples(s.start),
                        to: self.to_samples(s.end),
                        lane: s.lane,
                    })
                    .collect(),
            })
            .collect();
        schema::write_comps_onto(&mut self.g, cg, &self.tc, &comps, comp.active);
        (cg, region_start)
    }

    /// Each take folder a comp group of its own.
    fn take_folders(&mut self, b: Uuid, track: &Track) {
        for folder in track.take_folders.iter().filter(|f| f.length > 0.0) {
            let (cg, region_start) = self.add_comps(b, &folder.comp, folder.start, folder.length);
            self.g.set(cg, key::ACTIVE_TAKE, folder.active_lane.max(0));
            if folder.muted {
                self.g.set(cg, key::MUTED, true);
            }
            let length = self.to_samples(folder.length);
            let fade_in = self.to_samples(folder.fade_in).min(length);
            let fade_out = self.to_samples(folder.fade_out).min(length);
            boxtime::set_fade_in(&mut self.g, cg, fade_in, &self.tc);
            boxtime::set_fade_out(&mut self.g, cg, fade_out, &self.tc);
            for take in &folder.takes {
                self.clip(b, take, Some((cg, region_start)));
            }
        }
    }

    /// A clip onto track `b`, or a take into `comp` (the group and its start) where it has a lane.
    fn clip(&mut self, b: Uuid, clip: &Clip, comp: Option<(Uuid, i64)>) {
        let length = self.to_samples(clip.length);
        if length <= 0 {
            return;
        }
        let ratio = if clip.stretch_ratio > 0.0 {
            clip.stretch_ratio
        } else {
            1.0
        };
        // The offset is a position in the SOURCE, scaled into the timeline's domain.
        let offset = self.to_samples(clip.offset * ratio);
        let fade_in = self.to_samples(clip.fade_in).clamp(0, length);
        let fade_out = self.to_samples(clip.fade_out).clamp(0, length);
        if let (Some((cg, region_start)), true) = (comp, clip.lane >= 0) {
            let spec = TakeSpec {
                name: clip.name.clone(),
                offset,
                length,
                source_file: clip.source_file.clone(),
                lane: clip.lane,
                media: String::new(),
            };
            let take = schema::add_take(&mut self.g, cg, &self.tc, &spec);
            self.g.set(take, key::GAIN, clip.gain.max(0.0));
            self.g.set(take, key::MUTED, clip.muted);
            boxtime::set_fade_in(&mut self.g, take, fade_in, &self.tc);
            boxtime::set_fade_out(&mut self.g, take, fade_out, &self.tc);
            self.g
                .set(take, key::FADE_IN_CURVE, clip.fade_in_curve as i32);
            self.g
                .set(take, key::FADE_OUT_CURVE, clip.fade_out_curve as i32);
            self.set_channel_mode(take, clip);
            if clip.downmix_first_pair_only {
                self.out.first_pair_downmixes.push(take);
            }
            let position = self.to_samples(clip.position);
            self.out.takes.push(TakeWindow {
                take,
                region_start,
                position,
                offset,
                length,
            });
            self.add_media(&clip.source_file, take);
            return;
        }
        let id = self.g.create_box(types::AUDIO_CLIP);
        let spec = ClipSpec {
            name: clip.name.clone(),
            start: self.to_samples(clip.position),
            offset,
            length,
            gain: clip.gain.max(0.0),
            source_file: clip.source_file.clone(),
            media: String::new(),
        };
        schema::init_clip_box(&mut self.g, id, &self.tc, &spec);
        let g = &mut self.g;
        boxtime::set_fade_in(g, id, fade_in, &self.tc);
        boxtime::set_fade_out(g, id, fade_out, &self.tc);
        g.set(id, key::FADE_IN_CURVE, clip.fade_in_curve as i32);
        g.set(id, key::FADE_OUT_CURVE, clip.fade_out_curve as i32);
        g.set(id, key::MUTED, clip.muted);
        g.set(id, key::REVERSED, clip.reversed);
        g.set(id, key::PHASE_INVERT, clip.phase_invert);
        g.set(id, key::LOOP_ENABLED, clip.loop_enabled);
        if clip.colour != 0 {
            g.set(id, key::COLOUR, clip.colour as i32);
        }
        self.set_channel_mode(id, clip);
        if clip.downmix_first_pair_only {
            self.out.first_pair_downmixes.push(id);
        }
        // Absent unless asked for, so a session that stretched nothing imports as built by hand.
        if (ratio - 1.0).abs() > 1.0e-9 {
            self.g.set(id, key::STRETCH_RATIO, ratio);
        }
        if clip.transpose.abs() > 1.0e-9 {
            self.g.set(id, key::TRANSPOSE, clip.transpose);
        }
        schema::append_child(&mut self.g, b, key::CLIPS, id);
        self.add_media(&clip.source_file, id);
    }

    /// A chain onto the track's default tree, serial and in order, each plug-in at its defaults: the
    /// one `resolve` finds as itself, any other as a placeholder the runtime stands in for (its
    /// format `reaper` with the id `<format>:<key>`, or `logic`, which nothing instantiates). Both keep its
    /// bypass and, from REAPER, the source's chunk (`reaperState`).
    fn fx_chain(
        &mut self,
        track: Uuid,
        chain: &[ImportedFx],
        resolve: FxResolver<'_>,
        tally: &mut FxTally,
    ) {
        if chain.is_empty() {
            return;
        }
        let g = &mut self.g;
        let tree = match g
            .get_box(track)
            .and_then(|b| schema::child_ids(b, key::FX_TREES).first().copied())
        {
            Some(t) => t,
            None => schema::add_fx_tree(g, track, 0, 0, 1.0),
        };
        let mut layout = crate::fx_tree::Node::default(); // an empty serial
        let mut order = Vec::new();
        for fx in chain {
            let target = resolve(fx);
            let plugin = match target {
                Some(t) => {
                    tally.found += 1;
                    t
                }
                None => {
                    if !tally.placeholders.contains(&fx.display_name) {
                        tally.placeholders.push(fx.display_name.clone());
                    }
                    let (format, id) = match fx.format {
                        FxFormat::Logic => ("logic", fx.key.clone()),
                        format => ("reaper", format!("{}:{}", format.as_str(), fx.key)),
                    };
                    PluginRef::new(format, &id, &fx.display_name)
                }
            };
            let d = g.create_box(types::DEVICE);
            g.set(d, key::PLUGIN, plugin.to_value());
            g.set(d, key::NAME, plugin.name.as_str());
            g.set(d, key::MIX, 1.0);
            g.set(d, key::BYPASS, fx.bypassed);
            g.set(d, key::MUTED, false);
            g.set(d, key::SOLOED, false);
            if !fx.chunk.is_empty() {
                g.set(d, key::REAPER_STATE, fx.chunk.as_str());
            }
            schema::append_child(g, tree, key::FX, d);
            crate::fx_tree::append_device(&mut layout, order.len() as i32);
            order.push(d);
        }
        g.set(
            tree,
            key::FX_TREE,
            crate::fx_tree::index_tree_to_value(&layout, &order),
        );
    }

    /// The master is a flagged track like any other strip, built here so the imported master
    /// fader is not replaced by a default one.
    fn master(&mut self, root: Uuid, s: &ImportedSession) -> Uuid {
        let g = &mut self.g;
        let master = g.create_box(types::TRACK);
        schema::init_track_box(g, master, "Master", Uuid::nil());
        g.set(master, key::IS_MASTER, true);
        g.set(master, key::MASTER_SEND, false);
        g.set(master, key::GAIN, s.master_gain.max(0.0));
        g.set(master, key::PAN, s.master_pan.clamp(-1.0, 1.0));
        g.set(master, key::MUTED, s.master_muted);
        if s.master_channels != MIN_TRACK_CHANNELS {
            g.set(
                master,
                key::CHANNELS,
                s.master_channels
                    .clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS),
            );
        }
        schema::append_child(g, root, key::TRACKS, master);
        master
    }
}

/// A fresh project graph from a session, as C++ builds it: its FX chains are not imported, and its
/// report says so. `sample_rate` is the rate the audio will be read at (the engine's): the one place
/// the session's seconds meet samples.
pub fn to_graph(session: &ImportedSession, sample_rate: f64) -> Build {
    build(session, sample_rate, None)
}

/// [`to_graph`] with every FX chain brought in, the track's and the master's, each plug-in without
/// its settings: as itself where `resolve` finds it on this machine, else as a placeholder the
/// runtime stands in for. The report says how many came in and names the placeholders (Rust only:
/// C++ names the chains and imports none).
pub fn to_graph_importing_fx(
    session: &ImportedSession,
    sample_rate: f64,
    resolve: FxResolver<'_>,
) -> Build {
    build(session, sample_rate, Some(resolve))
}

fn build(session: &ImportedSession, sample_rate: f64, resolve: Option<FxResolver<'_>>) -> Build {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        FALLBACK_SAMPLE_RATE
    };
    let mut b = Builder {
        g: BoxGraph::new(),
        tc: TimeConv::new(sr),
        sr,
        out: Build::default(),
        media_by_path: BTreeMap::new(),
    };
    let first_bpm = session.tempo_points.first().map_or(DEFAULT_BPM, |p| p.bpm);
    let name = if session.name.is_empty() {
        "Imported"
    } else {
        &session.name
    };
    let root = schema::create_root(&mut b.g, name, first_bpm);

    b.g.begin_transaction();
    b.root_settings(root, session);
    // Every track box first: parents and sends address tracks by index.
    let boxes: Vec<Uuid> = session
        .tracks
        .iter()
        .map(|t| {
            let name = if t.name.is_empty() { "Track" } else { &t.name };
            schema::add_track_raw(&mut b.g, root, name, Uuid::nil(), true)
        })
        .collect();
    let mut fx = FxTally::default();
    for (i, track) in session.tracks.iter().enumerate() {
        let id = boxes[i];
        b.track_settings(id, i, track, &boxes);
        b.midi_clips(id, track);
        b.envelopes(id, track);
        let comp = b.comp_group(id, track);
        for clip in &track.clips {
            b.clip(id, clip, comp);
        }
        b.take_folders(id, track);
        if let Some(resolve) = resolve {
            b.fx_chain(id, &track.fx, resolve, &mut fx);
        }
    }
    let master = b.master(root, session);
    if let Some(resolve) = resolve {
        b.fx_chain(master, &session.master_fx, resolve, &mut fx);
    }
    b.g.commit_transaction();

    b.out.graph = b.g.to_value();
    b.out.report = session.report.clone();
    if let (Some(_), Some(line)) = (resolve, &session.fx_report_line) {
        let at = b.out.report.iter().position(|l| l == line).unwrap_or(0);
        b.out.report.retain(|l| l != line);
        let mut lines = Vec::new();
        if fx.found > 0 {
            lines.push(format!(
                "{} plug-in{} imported without {} settings",
                fx.found,
                if fx.found == 1 { "" } else { "s" },
                if fx.found == 1 { "its" } else { "their" }
            ));
        }
        if !fx.placeholders.is_empty() {
            lines.push(format!(
                "{} not on this machine (placeholders): {}",
                fx.placeholders.len(),
                fx.placeholders.join(", ")
            ));
        }
        let at = at.min(b.out.report.len());
        b.out.report.splice(at..at, lines);
    }
    b.out
}

/// One requested file after the runtime tried to read it: the media name its audio is held
/// under, the original rate and the channel count. `None` in the list: it could not be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadedMedia {
    pub media: String,
    pub source_rate: f64,
    pub channels: i32,
}

/// The graph half of binding the read media to the boxes waiting for it (`attachMedia`): each box
/// names its media (view state: an undo must not take a clip's audio away), each source's rate is
/// registered and the path recorded as seen. A file that could not be read is noted missing by its
/// file name, as C++ notes it, and its boxes stay. Returns how many boxes got audio; a downmix of a
/// source wider than two is added to `report`.
pub fn attach_media(
    project: &mut crate::project::Project,
    requests: &[MediaRequest],
    loaded: &[Option<LoadedMedia>],
    first_pair_downmixes: &[Uuid],
    report: Option<&mut Vec<String>>,
) -> i32 {
    let (mut attached, mut wider) = (0, 0);
    for (i, request) in requests.iter().enumerate() {
        let Some(Some(media)) = loaded.get(i) else {
            let name = std::path::Path::new(&request.file)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            project.note_missing_media(&name);
            continue;
        };
        let full = crate::paths::normalise(&request.file);
        project.register_media_source(&full, media.source_rate);
        project.record_media_seen(&media.media, std::path::Path::new(&full), media.source_rate);
        for &b in &request.clip_boxes {
            if project.graph().contains(b) {
                project
                    .graph_mut()
                    .set_view_property(b, key::MEDIA, media.media.as_str());
                attached += 1;
                if media.channels > 2 && first_pair_downmixes.contains(&b) {
                    wider += 1;
                }
            }
        }
    }
    if let (Some(report), true) = (report, wider > 0) {
        report.push(format!(
            "{wider}{}",
            if wider == 1 {
                " clip downmixed a source wider than two, where REAPER averages its first pair and keeps the rest; here every channel is folded in"
            } else {
                " clips downmixed sources wider than two, where REAPER averages their first pair and keeps the rest; here every channel is folded in"
            }
        ));
    }
    attached
}

/// Trims each imported take to the window its session asked for, once its source is read:
/// `window_limit` is the take's source length on the timeline as the runtime holds it (0 or less:
/// no audio, left whole).
pub fn apply_take_windows(
    project: &mut crate::project::Project,
    takes: &[TakeWindow],
    window_limit: impl Fn(Uuid) -> i64,
) {
    for tw in takes {
        let full = window_limit(tw.take);
        if full <= 0 || !project.graph().contains(tw.take) {
            continue;
        }
        let trim_l = tw.offset.clamp(0, full);
        let trim_r = (full - trim_l - tw.length).clamp(0, full - trim_l);
        project.set_take_edit(
            tw.take,
            tw.position - tw.region_start - trim_l,
            trim_l,
            trim_r,
        );
    }
}
