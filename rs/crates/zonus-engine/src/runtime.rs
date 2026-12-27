//! The runtime built from the model (the reconcile half of the C++ `Project`: `syncFromGraph`,
//! `updateTrackParams`, the FX tree slots of `reconcileFx`): engine tracks from the track boxes,
//! with their parameters, routing, sends and trees; the clips and comps are `runtime_clips.rs`.
//!
//! The runtime is DERIVED, as in C++: built only from the boxes, never edited by hand. This builds
//! it whole, which is what opening a project and an offline render need; the incremental reconcile
//! a live session runs follows with app-core.
//!
//! The envelopes are `runtime_automation.rs`; the devices `runtime_devices.rs`, made through the
//! `DeviceFactory` the caller hands in; a frozen track's capture comes from the freeze store
//! (`freeze_store::apply_frozen`). Not yet built from boxes: the hardware routing a device
//! resolves.

use zonus_box::{BoxData, Uuid, uuid_from_str};
use zonus_model::project::Project;
use zonus_model::schema::{self, key};
use zonus_model::tempo_map::{TempoMap, ticks_to_beats};
use zonus_model::timeline::DEFAULT_TRACK_HEIGHT_PX;
use zonus_plugin_api::devices::DeviceFactory;

use crate::engine::{Engine, EngineSettings};
use crate::metronome::MetronomeSettings;
use crate::pan_law::PanLaw;
use crate::runtime_devices::{DeviceSet, NoDevices};
use crate::track::{HwSend, PathPoint, Send, SendTap, Track, View};
use crate::track_params::TrackParams;
use crate::transport::Transport;

/// How the runtime is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildOptions {
    pub sample_rate: f64,
    pub block: usize,
    /// Committed stretches at final quality (R3): an export, a bounce, a freeze, the oracle.
    pub final_quality: bool,
}

fn path_point(p: zonus_model::project::PathPoint) -> PathPoint {
    match p as i32 {
        1 => PathPoint::PostPan,
        2 => PathPoint::PostFader,
        _ => PathPoint::PrePan,
    }
}

fn uuid_of(v: &zonus_box::Value) -> Uuid {
    let s = v.to_text();
    if s.is_empty() {
        Uuid::nil()
    } else {
        uuid_from_str(&s)
    }
}

/// The values a track's controls change while it plays -- gain, pan, width, mute, solo, solo
/// safe, always live, polarity, arm, monitoring -- from its box onto its live parameters: what a header or a
/// strip edit needs the engine to hear without rebuilding the track.
pub fn apply_live_params(p: &TrackParams, b: &BoxData) {
    let has = |k: &str| b.has(k);
    p.set_gain(b.get(key::GAIN).to_double() as f32);
    p.set_pan(b.get(key::PAN).to_double() as f32);
    p.set_width(if has(key::WIDTH) {
        b.get(key::WIDTH).to_double() as f32
    } else {
        1.0
    });
    p.set_muted(b.get(key::MUTED).to_bool());
    p.set_soloed(b.get(key::SOLOED).to_bool());
    p.set_solo_safe(has(key::SOLO_SAFE) && b.get(key::SOLO_SAFE).to_bool());
    p.set_always_live(has(key::ALWAYS_LIVE) && b.get(key::ALWAYS_LIVE).to_bool());
    p.set_fx_chain_bypassed(has(key::FX_CHAIN_BYPASS) && b.get(key::FX_CHAIN_BYPASS).to_bool());
    p.set_phase_invert(has(key::PHASE_INVERT) && b.get(key::PHASE_INVERT).to_bool());
    p.set_armed(b.get(key::ARMED).to_bool());
    p.set_monitoring(b.get(key::MONITORING).to_bool());
}

/// A track box's parameters onto its runtime track (`updateTrackParams`). Absent keys read as the
/// values a project saved before them had.
pub fn apply_track_box(t: &mut Track, b: &BoxData) {
    let has = |k: &str| b.has(k);
    t.set_name(b.get(key::NAME).to_text());
    let p = std::sync::Arc::clone(t.params());
    apply_live_params(&p, b);
    let int_or0 = |k: &str| if has(k) { b.get(k).to_int() } else { 0 };
    p.set_parent_mapping(
        int_or0(key::PARENT_SRC_CHANNEL),
        int_or0(key::PARENT_COUNT),
        int_or0(key::PARENT_CHANNEL),
    );
    t.set_num_channels(schema::track_width_of(b));
    p.set_frozen_enabled(has(key::FROZEN) && b.get(key::FROZEN).to_bool());
    let colour = b.get(key::COLOUR).to_int();
    if colour != 0 {
        t.set_colour(colour as u32);
    }
    let h = b.get(key::HEIGHT_PX).to_int();
    t.set_height(if h > 0 { h } else { DEFAULT_TRACK_HEIGHT_PX });
    t.set_collapse_state(b.get(key::FOLDER_COLLAPSE).to_int());
    t.set_hidden_in(
        View::Arrangement,
        b.get(key::HIDDEN_IN_ARRANGEMENT).to_bool(),
    );
    t.set_hidden_in(View::Mixer, b.get(key::HIDDEN_IN_MIXER).to_bool());
    t.set_mixer_width(b.get(key::MIXER_WIDTH).to_int());
    t.set_parent_box_id(uuid_of(&b.get(key::PARENT)));
    p.set_master_send(!has(key::MASTER_SEND) || b.get(key::MASTER_SEND).to_bool());
    t.set_master(b.get(key::IS_MASTER).to_bool());
    t.set_vca(has(key::IS_VCA) && b.get(key::IS_VCA).to_bool());
    let masters = b
        .get(key::VCA_MASTERS)
        .as_array()
        .map(|a| a.iter().map(uuid_of).filter(|u| !u.is_nil()).collect())
        .unwrap_or_default();
    t.set_vca_masters(masters);

    let sends = b
        .get(key::SENDS)
        .as_array()
        .map(|a| {
            a.iter()
                .map(|sv| Send {
                    target: uuid_of(sv.get("target")),
                    gain: sv.get("gain").to_double() as f32,
                    pan: sv.get("pan").to_double() as f32,
                    tap: if sv.has_property("tap") {
                        SendTap::from_i32(sv.get("tap").to_int())
                    } else if sv.get("pre").to_bool() {
                        SendTap::PreFader
                    } else {
                        SendTap::PostFader
                    },
                    mute: sv.get("mute").to_bool(),
                    phase: sv.get("phase").to_bool(),
                    src_first: sv.get("srcChannel").to_int().max(0),
                    src_count: sv.get("srcCount").to_int().max(0),
                    dst_first: sv.get("dstChannel").to_int().max(0),
                })
                .filter(|s| !s.target.is_nil())
                .collect()
        })
        .unwrap_or_default();
    t.set_sends(sends);

    // Hardware sends keep their bus by name; the channels it resolves to are a device's, so offline
    // they stay unresolved (and an offline render skips them anyway).
    let hw = b
        .get(key::HW_SENDS)
        .as_array()
        .map(|a| {
            a.iter()
                .map(|sv| HwSend {
                    bus: sv.get("bus").to_text(),
                    gain: sv.get("gain").to_double() as f32,
                    pan: sv.get("pan").to_double() as f32,
                    tap: SendTap::from_i32(sv.get("tap").to_int()),
                    mute: sv.get("mute").to_bool(),
                    phase: sv.get("phase").to_bool(),
                    src_first: sv.get("srcChannel").to_int().max(0),
                    src_count: sv.get("srcCount").to_int().max(0),
                    dst_first: sv.get("dstChannel").to_int().max(0),
                    ..HwSend::default()
                })
                .collect()
        })
        .unwrap_or_default();
    t.set_hw_sends(hw);

    t.set_midi_source_name(b.get(key::MIDI_INPUT).to_text());
    t.set_midi_output_name(b.get(key::MIDI_OUTPUT).to_text());
    p.set_midi_output_channel(b.get(key::MIDI_OUTPUT_CHANNEL).to_int());
    let bus = b.get(key::INPUT_BUS).to_text();
    if bus == zonus_model::timeline::NONE_SENTINEL {
        p.set_input_none();
    } else {
        p.set_input_default();
    }
    t.set_input_bus_name(bus);
}

/// The track's input bus and its hardware sends' busses, by name, onto this machine's channels
/// (C++ `resolveInputRouting` and `resolveHwSends`): a bound input bus gives every channel of it, in
/// order; a bound output bus its channels, as many as a track has at most. A name with no binding
/// stays unresolved -- the input the default channels, the send silent -- never channels 0/1.
fn resolve_busses(t: &mut Track, bindings: &zonus_model::bus_bindings::BusBindings) {
    let name = t.input_bus_name().to_string();
    if name != zonus_model::timeline::NONE_SENTINEL
        && let Some(ch) = bindings.input(&name)
    {
        t.params().set_input_channels(ch);
    }
    let mut hw = t.hw_sends().to_vec();
    for h in &mut hw {
        h.num_outputs = 0;
        if let Some(ch) = bindings.output(&h.bus) {
            let n = ch.len().min(h.outputs.len());
            h.outputs[..n].copy_from_slice(&ch[..n]);
            h.num_outputs = n as i32;
        }
    }
    t.set_hw_sends(hw);
}

/// The track's FX trees from its tree boxes: slot 0 is the default, every further box a tree with
/// its anchors, its switch and its wet. Their devices are `runtime_devices::build_devices`.
fn apply_fx_trees(t: &mut Track, project: &Project, b: &BoxData) {
    let trees = schema::child_ids(b, key::FX_TREES);
    let Some(first) = trees.first() else {
        return;
    };
    t.set_fx_tree_box_id(0, *first);
    for id in trees.iter().skip(1) {
        t.add_fx_tree(
            *id,
            path_point(project.fx_tree_tap(*id)),
            path_point(project.fx_tree_return(*id)),
            project.fx_tree_wet(*id),
        );
    }
    for (slot, id) in trees.iter().enumerate() {
        t.set_fx_tree_anchors(
            slot,
            path_point(project.fx_tree_tap(*id)),
            path_point(project.fx_tree_return(*id)),
        );
        t.set_fx_tree_enabled(slot, project.is_fx_tree_enabled(*id));
        t.set_fx_tree_wet(slot, project.fx_tree_wet(*id));
    }
}

/// Every track of `project`, in the root's order, built and prepared; then the engine's maps and
/// pan law from the root. No device is made: each is a stand-in. Allocates and reads media:
/// message thread.
pub fn build(
    project: &mut Project,
    engine: &mut Engine,
    opts: &BuildOptions,
) -> Result<(), String> {
    build_with_devices(project, engine, opts, &mut NoDevices).map(|_| ())
}

/// [`build`], every device made through `factory`. The set holds the instances whose processors
/// the engine's tracks run: keep it until the engine's tracks are gone.
pub fn build_with_devices(
    project: &mut Project,
    engine: &mut Engine,
    opts: &BuildOptions,
    factory: &mut dyn DeviceFactory,
) -> Result<DeviceSet, String> {
    engine.prepare(opts.sample_rate, opts.block);
    let mut media = crate::runtime_clips::MediaCache::default();
    let (tracks, devices) = build_tracks_with_devices(project, opts, &mut media, factory);
    engine.set_tracks(tracks);
    apply_maps(
        project,
        engine.transport(),
        engine.settings(),
        &engine.metronome_settings(),
    );
    Ok(devices)
}

/// The tracks alone, prepared, for an engine that may already be running (`EngineHandle::rebuild`).
pub fn build_tracks(project: &mut Project, opts: &BuildOptions) -> Vec<Track> {
    build_tracks_with(project, opts, crate::runtime_clips::MediaCache::default())
}

/// The tracks, their media resolved through `media` (one that streams, for the live engine).
pub fn build_tracks_with(
    project: &mut Project,
    opts: &BuildOptions,
    mut media: crate::runtime_clips::MediaCache,
) -> Vec<Track> {
    build_tracks_with_cache(project, opts, &mut media)
}

/// The same, leaving `media` with what it learnt: which clips read which streamed sources.
pub fn build_tracks_with_cache(
    project: &mut Project,
    opts: &BuildOptions,
    media: &mut crate::runtime_clips::MediaCache,
) -> Vec<Track> {
    build_tracks_with_devices(project, opts, media, &mut NoDevices).0
}

/// The tracks, every device made through `factory`, and the set holding their instances (keep it
/// until the tracks are gone).
pub fn build_tracks_with_devices(
    project: &mut Project,
    opts: &BuildOptions,
    media: &mut crate::runtime_clips::MediaCache,
    factory: &mut dyn DeviceFactory,
) -> (Vec<Track>, DeviceSet) {
    build_tracks_reusing(project, opts, media, factory, None)
}

/// [`build_tracks_with_devices`], keeping every device of `previous` whose box still names it
/// (`runtime_devices`): its instance moves into the returned set, its processor is shared with the
/// tracks `previous` was built with, so `previous` must still outlive those tracks.
pub fn build_tracks_reusing(
    project: &mut Project,
    opts: &BuildOptions,
    media: &mut crate::runtime_clips::MediaCache,
    factory: &mut dyn DeviceFactory,
    mut previous: Option<&mut DeviceSet>,
) -> (Vec<Track>, DeviceSet) {
    let mut devices = DeviceSet::default();
    // Seconds become samples at the ENGINE's rate (`prepareForEngine`), which a project opened at
    // another rate than it declares does not share.
    project.prepare_for_engine(opts.sample_rate);
    let ids = project.tracks();
    let mut tracks = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        let Some(b) = project.track_box(*id).cloned() else {
            continue;
        };
        let mut t = Track::new(i as i32 + 1, b.get(key::NAME).to_text());
        t.set_box_id(*id);
        apply_track_box(&mut t, &b);
        resolve_busses(&mut t, project.bus_bindings());
        t.prepare(opts.sample_rate, opts.block);
        apply_fx_trees(&mut t, project, &b);
        crate::runtime_devices::build_devices(
            &mut t,
            project,
            &b,
            opts,
            factory,
            &mut devices,
            previous.as_deref_mut(),
        );
        let mut bindings = crate::runtime_automation::track_bindings(project, *id, t.sends());
        bindings.extend(crate::runtime_automation::tree_bindings(
            project, &b, &t, &devices,
        ));
        t.set_automation(bindings);
        let captures = crate::runtime_cc_captures::cc_captures(project, &b, &t, &devices);
        t.set_cc_captures(captures);
        crate::runtime_clips::build_clips(&mut t, project, &b, opts, media);
        crate::runtime_clips::build_comps(&mut t, project, &b, opts, media);
        build_midi_clips(&mut t, project, &b);
        crate::freeze_store::apply_frozen(&mut t, project, *id, opts.sample_rate, media);
        tracks.push(t);
    }
    // A track is a folder when another track names it as its parent.
    let parents: Vec<Uuid> = tracks.iter().map(Track::parent_box_id).collect();
    for t in &mut tracks {
        let id = t.box_id();
        t.set_folder(parents.contains(&id));
    }
    (tracks, devices)
}

/// The track's MIDI clips from their boxes (`reconcileMidiClips`): rebuilt outright, a clip being
/// a note vector and a few integers.
fn build_midi_clips(t: &mut Track, project: &Project, b: &BoxData) {
    let clips = schema::child_ids(b, key::MIDI_CLIPS)
        .into_iter()
        .filter_map(|id| project.graph().get_box(id))
        .map(zonus_model::midi_clip_io::read)
        .collect();
    t.set_midi_clips(clips);
}

/// The project's tempo and meter maps onto the transport and the click, and its pan law.
pub fn apply_maps(
    project: &Project,
    transport: &Transport,
    settings: &EngineSettings,
    metronome: &MetronomeSettings,
) {
    transport.set_tempo_map(project.tempo_map());
    transport.set_meter_map(project.meter_map());
    settings.set_pan_law(PanLaw::from_i32(project.pan_law()));
    metronome.set_tempo_map(&project.tempo_map());
    metronome.set_meter_map(&project.meter_map());
}

impl crate::live_callback::EngineHandle {
    /// Every track's live values from its box again (`apply_live_params`): after an edit of a
    /// control, which changes no structure.
    pub fn apply_live_params(&self, project: &Project) {
        for info in &self.tracks {
            if let Some(b) = project.graph().get_box(info.box_id) {
                apply_live_params(&info.params, b);
            }
        }
    }

    /// Every streamed source a clip reads at timeline sample `pos`, or will within `ahead`
    /// samples, read into memory now: before the transport plays from a new place, so its first
    /// blocks find their audio rather than silence -- and no track sounds while another is still
    /// missing. Message thread; it reads the files.
    pub fn prime(&self, pos: i64, ahead: i64) {
        self.prime_task(pos, ahead).run();
    }

    /// The same work as a task another thread can run, so a locate that need not wait for it (the
    /// transport stopped) does not hold the message thread.
    pub fn prime_task(&self, pos: i64, ahead: i64) -> crate::runtime_clips::PrimeTask {
        crate::runtime_clips::PrimeTask {
            uses: self.stream_uses.clone(),
            pos,
            ahead,
        }
    }

    /// The tracks the engine plays, as it was last handed them: their boxes and live parameters
    /// (meters included).
    pub fn track_infos(&self) -> &[crate::live_record::TrackInfo] {
        &self.tracks
    }

    /// The live parameters of the track whose box is `id`.
    pub fn track_params(&self, id: Uuid) -> Option<&std::sync::Arc<TrackParams>> {
        self.tracks
            .iter()
            .find(|t| t.box_id == id)
            .map(|t| &t.params)
    }

    /// How many media files the last build opened, kept for the next.
    pub fn kept_media(&self) -> usize {
        self.media_kept.len()
    }

    /// The source the last build opened for the media `name` (a clip box's `media`), at the
    /// engine's rate, for what reads a clip's audio off the audio thread -- the spectral waveforms
    /// -- without opening the file a second time. None when no clip of that build plays it.
    pub fn kept_source(
        &self,
        project: &Project,
        name: &str,
    ) -> Option<zonus_media::source::AudioSourcePtr> {
        self.media_kept.source(project, name)
    }

    /// Send `index` of the track whose box is `track` heard at `linear` from the next block, while
    /// a control drags it (C++ `Track::setSendGainLive`); the release commits the box, and the next
    /// rebuild plays the box again. False when that track or send is not playing (or is past
    /// `MAX_LIVE_SENDS`). Any thread, no lock.
    pub fn set_send_gain_live(&self, track: Uuid, index: usize, linear: f32) -> bool {
        self.playing_send(track, index)
            .is_some_and(|p| p.set_send_gain_live(index, linear))
    }

    /// Per device box of the playing tracks, the track channels it runs on (C++
    /// `fxTreeGraph (tree)->deviceWidth (index)`): what the FX panel shows beside the window it
    /// asked for ("All (on 1-2)"). As the last build laid it out. Message thread.
    pub fn device_widths(&self) -> Vec<(Uuid, i32)> {
        self.tracks
            .iter()
            .flat_map(|t| t.device_widths.iter().copied())
            .collect()
    }

    /// The clip, take or comp group of box `clip` heard at gain `linear` from the next block, while
    /// a drag sets it (C++ `ArrangementView` writing the runtime clip's or comp result's gain);
    /// `None` plays its own gain again (an Esc). The release commits the box
    /// (`Project::set_clip_gain`), and the next rebuild plays the box regardless. False when that
    /// box is not playing. Any thread, no lock.
    pub fn set_clip_gain_live(&self, clip: Uuid, linear: Option<f32>) -> bool {
        let live = self
            .tracks
            .iter()
            .flat_map(|t| t.gains_live.iter())
            .find(|(id, _)| *id == clip);
        live.map(|(_, g)| g.store(linear.map_or(f32::NAN, |v| v.max(0.0))))
            .is_some()
    }

    /// The playing device of box `device` heard at mix `wet` (0..1) from the next block, while a
    /// slider drags it (C++ `FxChainPanel` writing the processor's mix); the release commits the
    /// box (`Project::set_effect_mix`), and the next rebuild plays the box again. It outranks an
    /// envelope. False when the device is not playing. Any thread, no lock.
    pub fn set_effect_mix_live(&self, device: Uuid, wet: f32) -> bool {
        let live = self
            .tracks
            .iter()
            .flat_map(|t| t.mixes_live.iter())
            .find(|(id, _)| *id == device);
        live.map(|(_, m)| m.store(wet.clamp(0.0, 1.0))).is_some()
    }

    /// FX tree `tree` of `track` returning at `level` (0..1) from the next block, while a slider
    /// drags it; the release commits the box (`Project::set_fx_tree_wet`), and the next rebuild
    /// plays the box again. It outranks an envelope. False when that tree is not playing. Any
    /// thread, no lock.
    pub fn set_tree_return_live(&self, track: Uuid, tree: Uuid, level: f32) -> bool {
        let live = self
            .tracks
            .iter()
            .filter(|t| t.box_id == track)
            .flat_map(|t| t.trees_live.iter())
            .find(|(id, _)| *id == tree);
        live.map(|(_, w)| w.store(level.clamp(0.0, 1.0))).is_some()
    }

    /// The same for the send's pan, -1..1 (C++ `setSendPanLive`).
    pub fn set_send_pan_live(&self, track: Uuid, index: usize, pan: f32) -> bool {
        self.playing_send(track, index)
            .is_some_and(|p| p.set_send_pan_live(index, pan))
    }

    /// Hardware send `index` of `track` heard at `linear` from the next block, while a control
    /// drags it (C++ `Track::setHwSendGainLive`); as `set_send_gain_live`.
    pub fn set_hw_send_gain_live(&self, track: Uuid, index: usize, linear: f32) -> bool {
        self.playing_hw_send(track, index)
            .is_some_and(|p| p.set_hw_send_gain_live(index, linear))
    }

    /// The same for its pan, -1..1 (C++ `setHwSendPanLive`).
    pub fn set_hw_send_pan_live(&self, track: Uuid, index: usize, pan: f32) -> bool {
        self.playing_hw_send(track, index)
            .is_some_and(|p| p.set_hw_send_pan_live(index, pan))
    }

    fn playing_hw_send(&self, track: Uuid, index: usize) -> Option<&std::sync::Arc<TrackParams>> {
        self.tracks
            .iter()
            .find(|t| t.box_id == track && index < t.hw_sends)
            .map(|t| &t.params)
    }

    fn playing_send(&self, track: Uuid, index: usize) -> Option<&std::sync::Arc<TrackParams>> {
        self.tracks
            .iter()
            .find(|t| t.box_id == track && index < t.sends)
            .map(|t| &t.params)
    }

    /// Media streams from now on (`MediaCache::streamed`), or is read whole again (None).
    pub fn set_stream_media(&mut self, stream: Option<crate::runtime_clips::StreamMedia>) {
        self.stream_media = stream;
    }

    /// Rebuild every track from `project` at the stream's rate and block size and hand them over;
    /// the maps and the pan law follow. Media streams when `set_stream_media` said so; devices are
    /// made through `set_device_factory`'s factory. What an edit leaves as it was is not made
    /// again: every device the playing set holds whose box still names it, instance and editor and
    /// all (C++ `reconcileFx`), the stretch renders (`stretch_cache`), and every media file the
    /// last build opened (`MediaKept`). Returns where the content ends, in samples. Message
    /// thread.
    pub fn rebuild(&mut self, project: &mut Project) -> Result<i64, String> {
        let opts = BuildOptions {
            sample_rate: self.shape().sample_rate(),
            block: self.shape().max_frames(),
            final_quality: false,
        };
        if opts.sample_rate <= 0.0 || opts.block == 0 {
            return Err("The audio device has not started yet.".into());
        }
        let media = match &self.stream_media {
            Some(s) => crate::runtime_clips::MediaCache::streamed(s.clone()),
            None => crate::runtime_clips::MediaCache::default(),
        };
        let mut media = media
            .with_stretch_cache(std::rc::Rc::clone(&self.stretches.cache))
            .with_kept(std::mem::take(&mut self.media_kept));
        let mut factory = self.device_factory.take();
        // The playing set's devices are kept where their boxes still name them. While the build
        // holds the sets, the project's `running_devices` answers nothing.
        let (tracks, devices) = {
            let sets = std::rc::Rc::clone(&self.device_sets.0);
            let mut sets = sets.borrow_mut();
            let previous = sets.last_mut().map(|(_, d)| d);
            match factory.as_deref_mut() {
                Some(f) => build_tracks_reusing(project, &opts, &mut media, f, previous),
                None => build_tracks_reusing(project, &opts, &mut media, &mut NoDevices, previous),
            }
        };
        self.device_factory = factory;
        let mut tracks = tracks;
        self.automation.adopt(&mut tracks);
        let fresh = media.fresh_uses();
        self.stream_uses = std::mem::take(&mut media.uses);
        self.media_kept = media.take_kept();
        let end = content_end(&tracks, &project.tempo_map(), opts.sample_rate);
        // A clip moved to another track while playing has a stream of its own there.
        if self.transport().is_playing() && !fresh.is_empty() {
            crate::runtime_clips::PrimeTask {
                uses: fresh,
                pos: self.transport().position(),
                ahead: 0,
            }
            .run();
        }
        self.set_tracks_with_devices(tracks, devices)?;
        apply_maps(
            project,
            self.transport(),
            self.settings(),
            self.metronome_settings(),
        );
        Ok(end)
    }

    /// Every stand-in made again (C++ `Project::retryMissingDevices`, after a plug-in scan): the
    /// next build keeps every real device and asks the factory once more for each stand-in --
    /// the real device where it can make it now, a stand-in again where it still cannot. Rebuilds;
    /// returns how many came back. The boxes are untouched: nothing here is an edit. Err when the
    /// devices are held (the GUI has them) or the rebuild fails. Message thread.
    pub fn retry_missing_devices(&mut self, project: &mut Project) -> Result<usize, String> {
        let before = {
            let mut set = self
                .devices_mut()
                .ok_or("The devices are in use; try again in a moment.")?;
            let n = set.missing().len();
            set.retry_missing = n > 0;
            n
        };
        if before == 0 {
            return Ok(0);
        }
        self.rebuild(project)?;
        let after = self.devices_mut().map_or(0, |s| s.missing().len());
        Ok(before.saturating_sub(after))
    }
}

/// Where ONE track's content begins and ends (C++ `getTrackContentRange`): the earliest sample any
/// of its clips, comp regions or MIDI clips (through `map` at `sample_rate`) reaches, and the
/// latest; none for a track with nothing on it. A freeze renders exactly this, so the track's own
/// capture is NOT counted -- folding it in would make every re-freeze longer than the last.
pub fn track_content_range(t: &Track, map: &TempoMap, sample_rate: f64) -> Option<(i64, i64)> {
    let clips = t.clips().iter().map(|c| (c.start_sample(), c.end_sample()));
    let comps = t
        .comp_groups()
        .iter()
        .map(|g| (g.region_start(), g.region_start() + g.region_length()));
    // Truncated, as C++ casts the seconds.
    let to_sample = |tick: i64| (map.beat_to_time(ticks_to_beats(tick)) * sample_rate) as i64;
    let midi = t
        .midi_clips()
        .iter()
        .filter(|_| sample_rate > 0.0)
        .map(|c| {
            (
                to_sample(c.timeline_start_tick),
                to_sample(c.timeline_start_tick + c.window_length_ticks),
            )
        });
    clips
        .chain(comps)
        .chain(midi)
        .reduce(|(s, e), (a, b)| (s.min(a), e.max(b)))
}

/// Where the content of `tracks` ends (`getContentEndSamples`): every track's own range
/// ([`track_content_range`], so the two cannot disagree about what a clip reaches), and a freeze
/// that reaches past them -- a capture holds the tail the chain was still sounding, and it is what
/// plays. Counting the MIDI clips matters: a track of notes alone otherwise ends at zero, and every
/// range measured from here treats it as empty.
pub fn content_end(tracks: &[Track], map: &TempoMap, sample_rate: f64) -> i64 {
    tracks
        .iter()
        .flat_map(|t| {
            let own = track_content_range(t, map, sample_rate).map(|(_, e)| e);
            let frozen = t.is_frozen().then(|| t.frozen_end());
            own.into_iter().chain(frozen)
        })
        .max()
        .unwrap_or(0)
        .max(0)
}

impl Engine {
    /// Where the project's content ends ([`content_end`] of its tracks, on the transport's map).
    pub fn content_end(&self) -> i64 {
        content_end(
            &self.tracks,
            &self.transport().tempo_map(),
            self.sample_rate(),
        )
    }
}
