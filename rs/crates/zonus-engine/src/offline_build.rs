//! An engine of the project's own, built from the message thread for a render faster than real time:
//! a freeze now, an export later. C++ renders through the LIVE engine with the device callback
//! detached (`beginOfflineRender`); here the live tracks belong to the audio thread, so the render
//! gets a second build of the whole project -- folders, sends and sidechains as live -- whose devices
//! are fresh instances given the state the playing ones hold (`Project::snapshot_plugin_states_for`,
//! the snapshot a save takes). The live engine plays on, untouched.
//!
//! Stretches are finished first (C++ `finaliseStretchesForRender`): every deferred render done now
//! and every clip at final quality, so a render never ships a draft or a clip still streaming.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::buffer::AudioBuffer;
use crate::engine::Engine;
use crate::live_callback::EngineHandle;
use crate::runtime::{BuildOptions, apply_maps, build_tracks_with_devices, track_content_range};
use crate::runtime_clips::{MediaCache, StreamMedia};
use crate::runtime_devices::{DeviceSet, NoDevices};
use crate::transport::Transport;
use crate::types::SampleCount;

/// A built offline engine and the devices its tracks run. The engine is dropped first: its
/// processors belong to the set's instances.
pub struct OfflineEngine {
    pub engine: Engine,
    devices: DeviceSet,
}

impl OfflineEngine {
    pub fn devices(&self) -> &DeviceSet {
        &self.devices
    }

    /// Queue a trial parameter value on this offline engine only.
    pub fn queue_parameter(&mut self, device: Uuid, key: &str, value: f32) -> bool {
        let Some(device) = self.devices.get(device) else {
            return false;
        };
        let Some(param) = device.params().iter().find(|param| param.key == key) else {
            return false;
        };
        let value = f64::from(value);
        if param.flags.read_only || !(param.min..=param.max).contains(&value) {
            return false;
        }
        self.engine
            .tracks_mut()
            .iter_mut()
            .find(|track| track.box_id() == device.track)
            .and_then(|track| track.fx_tree_graph_mut(device.tree))
            .is_some_and(|graph| graph.queue_param(device.index, param.id, value))
    }
}

impl EngineHandle {
    /// Every deferred stretch rendered now, on this thread (C++ `renderPendingStretches`); returns
    /// how many. The renders stay in the cache, so the live build uses them too.
    pub fn finalise_stretches_for_render(&self, project: &Project) -> usize {
        self.stretches
            .cache
            .borrow_mut()
            .render_pending(project, 0, None)
    }

    /// C++ `forcingFinalQuality`: while on, a rebuild of the playing tracks renders every stretch
    /// at final quality, now, whatever the project's draft setting. C++
    /// `upgradeStretchesToFinalQuality` (`ProjectClipsWarp.cpp:617-636`) is that flag around one
    /// reconcile and intends to leave the final buffers on the live clips ("deliberately NOT put
    /// back afterwards"); any later reconcile -- here any later rebuild -- drafts a clip again.
    /// The app does this before an export or a freeze: flag on, its own `adopt_engine` (the
    /// rebuild plus what follows one), flag off. Nothing is draft when the project's setting is
    /// off, so the caller skips it then.
    ///
    /// DEVIATION from the C++ app, awaiting the person's decision (keep Rust's final, or match C++'s
    /// real-time stream then draft): the C++ app runs with `setAsyncStretchRendering (true)`
    /// (`MainComponent.cpp:108`), and then `ensureClipStretch` defers every streamable clip even while
    /// `forcingFinalQuality` is set (`ProjectClipsStretch.cpp:268-273`: the async test ignores the
    /// flag), so after an export those clips stream through the real-time stretcher and the pump
    /// renders them as drafts again (`ProjectClipsWarp.cpp:564`). Rust renders them final and keeps
    /// them live, which is what C++'s comment intends, not what it does. C++'s `Tests_ClipStretch.cpp`
    /// and the corpus run with async off, which is why they do not see it.
    pub fn force_final_stretches(&self, on: bool) {
        self.stretches.cache.borrow_mut().force_final = on;
    }

    /// The whole project built into an engine of its own at the stream's rate and block size, at
    /// final quality, its devices made through the handle's factory with the playing ones' state.
    /// Message thread; reads media and makes every device again, so it is not cheap.
    pub fn offline_engine(&mut self, project: &mut Project) -> Result<OfflineEngine, String> {
        let opts = self.offline_build_options()?;
        project.snapshot_plugin_states();
        Ok(self.build_offline_engine(project, opts))
    }

    /// Repeat an offline build using the captured project settings, without resampling
    /// the playing plug-ins' state between measurements.
    pub fn offline_engine_from_saved_state(
        &mut self,
        project: &mut Project,
    ) -> Result<OfflineEngine, String> {
        let opts = self.offline_build_options()?;
        Ok(self.build_offline_engine(project, opts))
    }

    fn offline_build_options(&self) -> Result<BuildOptions, String> {
        let opts = BuildOptions {
            sample_rate: self.shape().sample_rate(),
            block: self.shape().max_frames(),
            final_quality: true,
        };
        if opts.sample_rate <= 0.0 || opts.block == 0 {
            return Err(
                "Zonus has not started its audio engine yet, so there is no rate to render at."
                    .into(),
            );
        }
        Ok(opts)
    }

    fn build_offline_engine(&mut self, project: &mut Project, opts: BuildOptions) -> OfflineEngine {
        self.finalise_stretches_for_render(project);
        // Sources of its own, reading blocking: the walk outruns any read-ahead, and the live
        // engine's sources, which must never block, are not touched.
        let media = match &self.stream_media {
            Some(s) => MediaCache::streamed(StreamMedia {
                blocking_reads: true,
                ..s.clone()
            }),
            None => MediaCache::default(),
        };
        let mut media = media.with_stretch_cache(std::rc::Rc::clone(&self.stretches.cache));
        let mut engine = Engine::new(Arc::new(Transport::new()));
        engine.prepare(opts.sample_rate, opts.block);
        let mut factory = self.device_factory.take();
        let (tracks, devices) = match factory.as_deref_mut() {
            Some(f) => build_tracks_with_devices(project, &opts, &mut media, f),
            None => build_tracks_with_devices(project, &opts, &mut media, &mut NoDevices),
        };
        self.device_factory = factory;
        engine.set_tracks(tracks);
        apply_maps(
            project,
            engine.transport(),
            engine.settings(),
            &engine.metronome_settings(),
        );
        OfflineEngine { engine, devices }
    }

    /// A freeze of `track` begun (C++ `toggleFreezeTrack`'s render): its own content range
    /// (`track_content_range`) plus `tail`, through the whole project, tapped just before the
    /// track's fader, on an offline build of its own that the render steps through (`FreezeRender`;
    /// its `finish` trims to what sounds). Err: the track cannot be frozen
    /// (`Project::can_freeze_track`'s reason), has nothing on it, or the render cannot start.
    /// Writing the capture and the flag are the caller's.
    pub fn begin_track_freeze(
        &mut self,
        project: &mut Project,
        track: Uuid,
        tail: SampleCount,
    ) -> Result<(OfflineEngine, crate::freeze::FreezeRender), String> {
        project.can_freeze_track(track)?;
        let mut off = self.offline_engine(project)?;
        let rate = off.engine.sample_rate();
        let index = off
            .engine
            .tracks()
            .iter()
            .position(|t| t.box_id() == track)
            .ok_or("That track is not in the project any more.")?;
        let (from, to) =
            track_content_range(&off.engine.tracks()[index], &project.tempo_map(), rate)
                .filter(|(s, e)| e > s)
                .ok_or("This track has nothing on it to render.")?;
        let render = crate::freeze::FreezeRender::begin(&mut off.engine, index, from, to, tail)?;
        Ok((off, render))
    }

    /// [`Self::begin_track_freeze`] stepped to the end in one go: the capture and the timeline
    /// sample it starts at. `progress` gets 0..1 and returns false to cancel; Ok(None): cancelled,
    /// or it renders to silence.
    pub fn render_track_freeze(
        &mut self,
        project: &mut Project,
        track: Uuid,
        tail: SampleCount,
        progress: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<(AudioBuffer, SampleCount)>, String> {
        let (mut off, render) = self.begin_track_freeze(project, track, tail)?;
        render.run(&mut off.engine, progress)
    }
}
