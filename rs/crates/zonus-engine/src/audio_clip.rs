//! A piece of audio placed on a track's timeline (the C++ `engine/AudioClip`): a window into an
//! immutable source, with gain, fades, reverse, loop, polarity, a channel mode, and optionally a
//! real-time stretch. The render lives in `audio_clip_render.rs`.
//!
//! The clip is a window into its source: a hidden head, the visible window, a hidden tail.
//! `source_offset` is the source index of the visible left edge, `visible_length` how much shows,
//! and `start_sample` the timeline position of `source_offset`.
//!
//! Built only from boxes by the model's reconcile (runtime-built-from-boxes); tests attach audio
//! through the model the same way.

use zonus_box::Uuid;
use zonus_media::source::{AudioSourcePtr, make_ram_source};
use zonus_media::stretch::{Engine, Mode};
use zonus_model::midi_play;
use zonus_model::timeline::FadeCurve;

use crate::buffer::AudioBuffer;
use crate::clip_stretch_player::ClipStretchPlayer;
use crate::types::SampleCount;
use crate::warp_schedule::WarpSchedule;

/// Which of the source's channels the clip plays (multichannel-design §4.2): every one, their
/// average, one of them, or a pair from `mode_channel`. The virtual source then maps into the
/// track as a file of its width always has, a mono one fanned out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelMode {
    #[default]
    Normal = 0,
    Downmix = 1,
    Single = 2,
    Pair = 3,
}

impl ChannelMode {
    /// The box's number; anything unknown plays normally.
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Downmix,
            2 => Self::Single,
            3 => Self::Pair,
            _ => Self::Normal,
        }
    }
}

/// A waveform lane: the source channels it draws, `first .. end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaveLane {
    pub first: i32,
    pub end: i32,
}

/// The real-time stretch: the player and the scratch it reads into, both sized on the message
/// thread so the render never allocates.
pub(crate) struct RtStretch {
    pub(crate) player: ClipStretchPlayer,
    pub(crate) scratch: AudioBuffer,
    /// The original read back to front, for a reversed clip (`ReversedSource`): the player runs
    /// forwards over it, through the mirrored schedule.
    pub(crate) reversed: AudioSourcePtr,
    /// The stretched length of the whole original AS IT STREAMS: where the mirrored reading starts
    /// from. A schedule may put the source's first sample after output 0 (one built with no media
    /// length, as C++ builds it, starts at the clip's ratio rather than at the first marker's); a
    /// forward stream then starts at that sample, so its audio runs that much early, and the
    /// mirror must measure the same span.
    pub(crate) out_len: SampleCount,
}

/// A fade's shape at `u` in 0..1, rising: shared by the renderer and the UI so the drawn curve is
/// what is heard.
pub fn fade_gain(curve: FadeCurve, u: f64) -> f32 {
    midi_play::fade_gain(curve as i32, u)
}

pub struct AudioClip {
    pub(crate) name: String,
    pub(crate) box_id: Uuid,
    /// What renders: `original`, or audio derived from it by a rendered stretch.
    pub(crate) source: AudioSourcePtr,
    /// The media as imported, at the engine rate; every stretch is applied to this, once.
    pub(crate) original: AudioSourcePtr,
    pub(crate) stretch_ratio: f64,
    pub(crate) rt: Option<Box<RtStretch>>,
    pub(crate) rt_ratio: f64,
    /// No points = uniform at `rt_ratio`; what `window_limit` measures with.
    pub(crate) rt_schedule: WarpSchedule,
    pub(crate) start_sample: SampleCount,
    pub(crate) source_offset: SampleCount,
    pub(crate) visible_length: SampleCount,
    pub(crate) gain: f32,
    /// The gain a drag is setting (NaN for none): played instead of `gain` until the next build
    /// (`EngineHandle::set_clip_gain_live`).
    pub(crate) gain_live: std::sync::Arc<crate::atomic::AtomicF32>,
    pub(crate) fade_in_len: SampleCount,
    pub(crate) fade_out_len: SampleCount,
    pub(crate) fade_in_curve: FadeCurve,
    pub(crate) fade_out_curve: FadeCurve,
    pub(crate) fade_in_xfade: bool,
    pub(crate) fade_out_xfade: bool,
    pub(crate) reversed: bool,
    pub(crate) muted: bool,
    pub(crate) phase_invert: bool,
    pub(crate) looped: bool,
    /// The part of the source a loop repeats, `(start, length)`, when the clip names one
    /// (`zonus_model::clip_loop`); None repeats the source from the head to its end.
    pub(crate) loop_region: Option<(SampleCount, SampleCount)>,
    pub(crate) colour_argb: u32,
    pub(crate) source_sample_rate: f64,
    pub(crate) channel_mode: ChannelMode,
    pub(crate) mode_channel: i32,
}

impl AudioClip {
    /// A window over all of `source` (shared, zero copy: split, duplicate and paste make new
    /// windows into the same media).
    pub fn new(name: impl Into<String>, source: AudioSourcePtr, start_sample: SampleCount) -> Self {
        let visible_length = source.len() as SampleCount;
        Self {
            name: name.into(),
            box_id: Uuid::nil(),
            original: source.clone(),
            source,
            stretch_ratio: 1.0,
            rt: None,
            rt_ratio: 1.0,
            rt_schedule: WarpSchedule::default(),
            start_sample,
            source_offset: 0,
            visible_length,
            gain: 1.0,
            gain_live: std::sync::Arc::new(crate::atomic::AtomicF32::new(f32::NAN)),
            fade_in_len: 0,
            fade_out_len: 0,
            fade_in_curve: FadeCurve::EqualPower,
            fade_out_curve: FadeCurve::EqualPower,
            fade_in_xfade: false,
            fade_out_xfade: false,
            reversed: false,
            muted: false,
            phase_invert: false,
            looped: false,
            loop_region: None,
            colour_argb: 0,
            source_sample_rate: 0.0,
            channel_mode: ChannelMode::Normal,
            mode_channel: 0,
        }
    }

    /// A clip over planar audio held in RAM.
    pub fn from_channels(
        name: impl Into<String>,
        channels: Vec<Vec<f32>>,
        start_sample: SampleCount,
    ) -> Self {
        let channels = if channels.is_empty() {
            vec![Vec::new()]
        } else {
            channels
        };
        Self::new(name, make_ram_source(channels), start_sample)
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn set_name(&mut self, n: impl Into<String>) {
        self.name = n.into();
    }
    pub fn box_id(&self) -> Uuid {
        self.box_id
    }
    pub fn set_box_id(&mut self, id: Uuid) {
        self.box_id = id;
    }
    pub fn start_sample(&self) -> SampleCount {
        self.start_sample
    }
    pub fn set_start_sample(&mut self, s: SampleCount) {
        self.start_sample = s;
    }

    /// How many samples the window may address: the source's length, or under a REAL-TIME stretch
    /// what the stretch will produce (the stretched audio never exists as a buffer, so measuring
    /// the source would clamp the window to the unstretched length and the clip would play short).
    pub fn window_limit(&self) -> SampleCount {
        if self.rt.is_some() {
            return self
                .rt_schedule
                .output_for_source(self.original.len() as SampleCount);
        }
        self.source.len() as SampleCount
    }

    pub fn source_offset(&self) -> SampleCount {
        self.source_offset
    }
    pub fn set_source_offset(&mut self, o: SampleCount) {
        let limit = self.window_limit();
        self.source_offset = o.clamp(0, limit.max(0));
        if !self.looped {
            // a looped clip repeats past its source, so only an unlooped one is cut to it
            self.visible_length = self.visible_length.min(limit - self.source_offset);
        }
    }

    /// Normally cut to what remains after the head; a looped clip may be longer than its source.
    pub fn set_visible_length(&mut self, len: SampleCount) {
        let max_len = if self.looped {
            SampleCount::MAX / 4
        } else {
            self.window_limit() - self.source_offset
        };
        self.visible_length = len.clamp(0, max_len.max(0));
    }

    pub fn is_looped(&self) -> bool {
        self.looped
    }
    pub fn set_looped(&mut self, l: bool) {
        self.looped = l;
    }
    /// The part of the source a loop repeats; None for the source from the head to its end.
    pub fn set_loop_region(&mut self, region: Option<(SampleCount, SampleCount)>) {
        self.loop_region = region;
    }
    /// The loop's cycle: which part of the source repeats and where the head falls in it.
    pub fn loop_cycle(&self) -> zonus_model::clip_loop::LoopCycle {
        zonus_model::clip_loop::LoopCycle::of(
            self.loop_region,
            self.source_offset,
            self.window_limit(),
        )
    }
    /// One loop cycle's length.
    pub fn loop_unit(&self) -> SampleCount {
        self.loop_cycle().unit
    }
    pub fn length_samples(&self) -> SampleCount {
        self.visible_length
    }
    pub fn end_sample(&self) -> SampleCount {
        self.start_sample + self.visible_length
    }
    pub fn num_channels(&self) -> usize {
        self.source.channels()
    }

    /// The rendering audio as planar RAM, or `None` when it is streamed.
    pub fn audio(&self) -> Option<&[Vec<f32>]> {
        self.source.ram()
    }
    pub fn source_buffer(&self) -> AudioSourcePtr {
        self.source.clone()
    }
    pub fn original_source(&self) -> AudioSourcePtr {
        self.original.clone()
    }

    /// Output length over input length; 1.0 when nothing is stretched.
    pub fn stretch_ratio(&self) -> f64 {
        self.stretch_ratio
    }
    pub fn is_stretched(&self) -> bool {
        (self.stretch_ratio - 1.0).abs() > 1.0e-9
    }

    /// The same audio re-presented (a device-rate change under an open project). Any rendered
    /// stretch is dropped; the window is re-applied by the reconcile that follows. Never drops a
    /// clip's audio for a conversion that failed.
    pub fn set_original_source(&mut self, media: AudioSourcePtr) {
        if media.is_empty() {
            return;
        }
        self.original = media;
        self.source = self.original.clone();
        self.stretch_ratio = 1.0;
    }

    /// Swap in audio derived from `original`; `None` (or empty) puts the original back. The buffer
    /// decides, not the ratio: a transposed clip has a derived buffer at ratio 1.0.
    pub fn set_stretched_source(&mut self, stretched: Option<AudioSourcePtr>, ratio: f64) {
        match stretched.filter(|s| !s.is_empty()) {
            None => {
                self.source = self.original.clone();
                self.stretch_ratio = 1.0;
            }
            Some(s) => {
                self.source = s;
                self.stretch_ratio = if ratio <= 0.0 { 1.0 } else { ratio };
            }
        }
    }

    /// A uniform real-time stretch: `set_realtime_stretch` with no points.
    pub fn set_realtime_ratio(
        &mut self,
        ratio: f64,
        semitones: f64,
        preserve_formants: bool,
        sample_rate: f64,
        max_block: usize,
        finer_engine: bool,
    ) {
        self.set_realtime_stretch(
            &WarpSchedule::uniform(ratio),
            semitones,
            preserve_formants,
            sample_rate,
            max_block,
            finer_engine,
        );
    }

    /// Play through a streaming stretcher instead of a rendered buffer, the ratio varying by the
    /// schedule. Message thread: everything the render needs is sized here. A neutral stretch (or
    /// an unusable rate) turns it off. The caller sets the window AFTER this, since only now does
    /// `window_limit` know the stretched length.
    pub fn set_realtime_stretch(
        &mut self,
        schedule: &WarpSchedule,
        semitones: f64,
        preserve_formants: bool,
        sample_rate: f64,
        max_block: usize,
        finer_engine: bool,
    ) {
        let ratio = schedule.head_rate;
        // A bend streams even at ratio 1: the time inside is being redistributed.
        let neutral =
            !schedule.is_warped() && (ratio - 1.0).abs() <= 1.0e-9 && semitones.abs() <= 1.0e-9;
        if sample_rate <= 0.0 || max_block == 0 || ratio <= 0.0 || neutral {
            self.clear_realtime_stretch();
            return;
        }
        let chans = self.original.channels().max(1);
        let out_len = schedule.output_for_source(self.original.len() as SampleCount)
            - schedule.output_for_source(0).max(0);
        let reversed: AudioSourcePtr = std::sync::Arc::new(
            crate::reversed_source::ReversedSource::new(self.original.clone()),
        );
        let rt = self.rt.get_or_insert_with(|| {
            Box::new(RtStretch {
                player: ClipStretchPlayer::new(),
                scratch: AudioBuffer::default(),
                reversed: reversed.clone(),
                out_len,
            })
        });
        rt.reversed = reversed;
        rt.out_len = out_len;
        if rt.scratch.num_channels() < chans || rt.scratch.num_samples() < max_block {
            rt.scratch.set_size(chans, max_block);
        }
        let engine = if finer_engine {
            Engine::Finer
        } else {
            Engine::default_for(Mode::RealTime)
        };
        rt.player.prepare(sample_rate, chans, max_block, 4, engine);
        rt.player
            .set_stretch(schedule, semitones, preserve_formants);
        self.rt_schedule = schedule.clone();
        self.rt_ratio = ratio;
        self.apply_rt_schedule();
    }

    pub fn clear_realtime_stretch(&mut self) {
        self.rt = None;
        self.rt_ratio = 1.0;
        self.rt_schedule = WarpSchedule::default();
    }

    pub fn is_realtime_stretched(&self) -> bool {
        self.rt.is_some()
    }

    /// The real-time player, for tests that count its re-primes.
    pub fn realtime_player(&self) -> Option<&ClipStretchPlayer> {
        self.rt.as_ref().map(|r| &r.player)
    }

    /// The mapping this clip's picture is drawn through, as one number a cache can watch.
    pub fn warp_signature(&self) -> u64 {
        self.rt_schedule.signature()
    }

    /// The source file's own rate before import resampled it; 0 unknown. Metadata only.
    pub fn source_sample_rate(&self) -> f64 {
        self.source_sample_rate
    }
    pub fn set_source_sample_rate(&mut self, hz: f64) {
        self.source_sample_rate = if hz > 0.0 { hz } else { 0.0 };
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }
    /// The gain it plays: a drag's live value while there is one, else its own.
    pub fn played_gain(&self) -> f32 {
        let live = self.gain_live.load();
        if live.is_nan() { self.gain } else { live }
    }
    pub fn set_gain(&mut self, g: f32) {
        self.gain = g;
    }
    pub fn is_reversed(&self) -> bool {
        self.reversed
    }
    /// Reversed under a real-time stretch, the player takes the mirrored schedule. Message thread.
    pub fn set_reversed(&mut self, r: bool) {
        self.reversed = r;
        self.apply_rt_schedule();
    }

    /// The real-time player's schedule for the way round the clip plays.
    fn apply_rt_schedule(&mut self) {
        let len = self.original.len() as SampleCount;
        let (reversed, forward) = (self.reversed, &self.rt_schedule);
        if let Some(rt) = self.rt.as_deref_mut() {
            let (semitones, formants) = (rt.player.semitones(), rt.player.formants());
            let schedule = if reversed {
                forward.mirrored(len)
            } else {
                forward.clone()
            };
            rt.player.set_stretch(&schedule, semitones, formants);
        }
    }
    pub fn is_muted(&self) -> bool {
        self.muted
    }
    pub fn set_muted(&mut self, m: bool) {
        self.muted = m;
    }
    pub fn is_phase_invert(&self) -> bool {
        self.phase_invert
    }
    pub fn set_phase_invert(&mut self, p: bool) {
        self.phase_invert = p;
    }
    /// Packed ARGB; alpha 0 inherits the track's.
    pub fn colour_argb(&self) -> u32 {
        self.colour_argb
    }
    pub fn has_colour(&self) -> bool {
        (self.colour_argb >> 24) != 0
    }
    pub fn set_colour_argb(&mut self, argb: u32) {
        self.colour_argb = argb;
    }

    /// A channel the source lacks is clamped to its last at render time, not refused here: the
    /// same box may meet a different file after a relink.
    pub fn set_channel_mode(&mut self, mode: ChannelMode, first_channel: i32) {
        self.channel_mode = mode;
        self.mode_channel = first_channel.max(0);
    }
    pub fn channel_mode(&self) -> ChannelMode {
        self.channel_mode
    }
    pub fn mode_channel(&self) -> i32 {
        self.mode_channel
    }

    /// How wide the clip's output is: the source's width in `Normal`, one for `Downmix` and
    /// `Single`, two for `Pair` (one for a mono source).
    pub fn output_channels(&self) -> i32 {
        let src = self.source.channels() as i32;
        match self.channel_mode {
            ChannelMode::Downmix | ChannelMode::Single => 1,
            ChannelMode::Pair => src.min(2),
            ChannelMode::Normal => src,
        }
    }

    /// How many of a track's channels a source `source_width` wide reaches: its own one for one,
    /// a mono source the first pair. Shared with a frozen track's capture.
    pub fn destination_reach(source_width: i32, dest_channels: i32) -> i32 {
        dest_channels.min(if source_width <= 1 { 2 } else { source_width })
    }

    /// How many channels this clip plays have no track channel to land on (§4.5).
    pub fn channels_not_reached(&self, dest_channels: i32) -> i32 {
        Self::outputs_not_reached(self.output_channels(), dest_channels)
    }

    /// How many of `out` played channels (`output_channels`) have no channel to land on in a
    /// track `dest_channels` wide: a mono output lands on the first pair, so it always does.
    pub fn outputs_not_reached(out: i32, dest_channels: i32) -> i32 {
        if out <= 1 {
            0
        } else {
            (out - Self::destination_reach(out, dest_channels)).max(0)
        }
    }

    /// The waveform's lanes for a buffer `num_channels` wide: one per channel played, or one over
    /// all of them for a downmix or a view folded to mono.
    pub fn wave_lanes(&self, num_channels: i32, fold_to_one: bool) -> Vec<WaveLane> {
        let n = num_channels.max(1);
        let last = n - 1;
        let lane = |first, end| WaveLane { first, end };
        match self.channel_mode {
            ChannelMode::Single => {
                let k = self.mode_channel.min(last);
                vec![lane(k, k + 1)]
            }
            ChannelMode::Pair => {
                let (a, b) = (
                    self.mode_channel.min(last),
                    (self.mode_channel + 1).min(last),
                );
                if fold_to_one || a == b {
                    vec![lane(a, b + 1)]
                } else {
                    vec![lane(a, a + 1), lane(b, b + 1)]
                }
            }
            ChannelMode::Downmix => vec![lane(0, n)],
            ChannelMode::Normal if fold_to_one => vec![lane(0, n)],
            ChannelMode::Normal => (0..n).map(|c| lane(c, c + 1)).collect(),
        }
    }

    /// The peak over the visible window, on the channels the clip PRODUCES (for a downmix, the
    /// loudest channel: an upper bound on their average, so normalising never clips). Offline.
    pub fn window_peak(&self) -> f32 {
        let n = self.length_samples();
        let len = self.source.len() as SampleCount;
        if n <= 0 || len <= 0 {
            return 0.0;
        }
        let first = self.source_offset.clamp(0, len - 1);
        let count = n.min(len - first) as usize;
        let src = self.source.channels() as i32;
        let downmix = self.channel_mode == ChannelMode::Downmix;
        let played = if downmix { src } else { self.output_channels() };
        (0..played)
            .map(|ch| {
                let sc = if downmix {
                    ch
                } else {
                    self.channel_map().source_channel(ch, src)
                };
                self.source.magnitude(sc as usize, first, count)
            })
            .fold(0.0f32, f32::max)
    }

    pub fn fade_in_len(&self) -> SampleCount {
        self.fade_in_len
    }
    pub fn fade_out_len(&self) -> SampleCount {
        self.fade_out_len
    }
    pub fn fade_in_curve(&self) -> FadeCurve {
        self.fade_in_curve
    }
    pub fn fade_out_curve(&self) -> FadeCurve {
        self.fade_out_curve
    }
    /// Whether a fade came from an auto-crossfade rather than the hand (a UI hint).
    pub fn fade_in_xfade(&self) -> bool {
        self.fade_in_xfade
    }
    pub fn fade_out_xfade(&self) -> bool {
        self.fade_out_xfade
    }
    pub fn set_fade_in_xfade(&mut self, x: bool) {
        self.fade_in_xfade = x;
    }
    pub fn set_fade_out_xfade(&mut self, x: bool) {
        self.fade_out_xfade = x;
    }
    pub fn set_fade_in(&mut self, len: SampleCount, curve: FadeCurve) {
        self.fade_in_len = len.clamp(0, self.length_samples().max(0));
        self.fade_in_curve = curve;
    }
    pub fn set_fade_out(&mut self, len: SampleCount, curve: FadeCurve) {
        self.fade_out_len = len.clamp(0, self.length_samples().max(0));
        self.fade_out_curve = curve;
    }
}
