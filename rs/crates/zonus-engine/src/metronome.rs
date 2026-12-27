//! The click (the C++ `engine/Metronome.h`): which beats fall in a block, and a short tone (or a
//! sample) mixed in for each, a higher pitch on the downbeat. The pulse list is the metronome's
//! real output: the tone, MIDI notes and the beat indicator all read the one list computed per
//! block, so they agree to the sample.
//!
//! Split as the track is: `MetronomeSettings` is what the message thread writes (atomics, and the
//! tempo map, meter map, patterns and samples published as `arc-swap` snapshots where C++ took
//! try-locks and fell back to a plain grid for a block); `Metronome` is the audio thread's voices.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use arc_swap::ArcSwapOption;
use zonus_model::click_notes::{
    Accent, NUM_SOUNDING_ACCENTS, PatternTable, SOUNDING_ACCENTS, Sound, beat_accent,
    default_sound, slot_of,
};
use zonus_model::meter_map::MeterMap;
use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::TimeSignature;

use crate::atomic::{AtomicF32, AtomicF64};
use crate::buffer::AudioBuffer;
use crate::click_sample::{SampleLoader, SampleSet, SampleVoice};
use crate::types::{BEATS_PER_BAR, SampleCount};
use zonus_dsp::ClickVoice;

/// One click in a block: where, and how strong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pulse {
    pub sample_offset: i32,
    pub accent: Accent,
}

/// The felt beat that STARTS in a block, clicking or not: what the beat indicator shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatMark {
    /// -1 when no felt beat starts in the block.
    pub beat_in_bar: i32,
    pub beats_in_bar: i32,
    pub accent: Accent,
    pub sig: TimeSignature,
}

impl Default for BeatMark {
    fn default() -> Self {
        Self {
            beat_in_bar: -1,
            beats_in_bar: 0,
            accent: Accent::Beat,
            sig: TimeSignature::default(),
        }
    }
}

impl BeatMark {
    pub fn valid(&self) -> bool {
        self.beat_in_bar >= 0
    }
}

/// A block's pulses, in a fixed array: it crosses the audio thread. The cap also stops a corrupt
/// map spinning the loop that fills it.
#[derive(Clone, Copy, Debug)]
pub struct PulseList {
    pub items: [Pulse; PulseList::CAPACITY],
    pub count: usize,
    pub last_beat: BeatMark,
}

impl PulseList {
    pub const CAPACITY: usize = 64;

    pub fn pulses(&self) -> &[Pulse] {
        &self.items[..self.count]
    }
}

impl Default for PulseList {
    fn default() -> Self {
        Self {
            items: [Pulse::default(); Self::CAPACITY],
            count: 0,
            last_beat: BeatMark::default(),
        }
    }
}

/// The last felt beat the audio thread reached, as the UI reads it; `sequence` moves with every
/// beat published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatState {
    pub sequence: u32,
    pub beat_in_bar: i32,
    pub beats_in_bar: i32,
    pub accent: Accent,
    pub sig: TimeSignature,
}

fn accent_from(v: u64) -> Accent {
    match v {
        0 => Accent::Downbeat,
        1 => Accent::Accent,
        3 => Accent::Subdivision,
        4 => Accent::Off,
        _ => Accent::Beat,
    }
}

/// What the message thread sets.
pub struct MetronomeSettings {
    enabled: AtomicBool,
    during_playback: AtomicBool,
    during_recording: AtomicBool,
    levels: [AtomicF32; NUM_SOUNDING_ACCENTS],
    freqs: [AtomicF64; NUM_SOUNDING_ACCENTS],
    lengths: [AtomicI32; NUM_SOUNDING_ACCENTS],
    subdivision: AtomicI32,
    stride: AtomicI32,
    published_beat: AtomicU64,
    tempo: ArcSwapOption<TempoMap>,
    meter: ArcSwapOption<MeterMap>,
    patterns: ArcSwapOption<PatternTable>,
    samples: ArcSwapOption<SampleSet>,
    /// What a publish replaced, kept until the next one so the audio thread never drops the last
    /// reference; and the loader's cache. Message thread only.
    retired: Mutex<Retired>,
}

#[derive(Default)]
struct Retired {
    tempo: Option<Arc<TempoMap>>,
    meter: Option<Arc<MeterMap>>,
    patterns: Option<Arc<PatternTable>>,
    samples: Option<Arc<SampleSet>>,
    loader: SampleLoader,
}

impl Default for MetronomeSettings {
    fn default() -> Self {
        let s = Self {
            enabled: AtomicBool::new(false),
            during_playback: AtomicBool::new(true),
            during_recording: AtomicBool::new(true),
            levels: std::array::from_fn(|_| AtomicF32::new(0.0)),
            freqs: std::array::from_fn(|_| AtomicF64::new(0.0)),
            lengths: std::array::from_fn(|_| AtomicI32::new(0)),
            subdivision: AtomicI32::new(1),
            stride: AtomicI32::new(1),
            published_beat: AtomicU64::new(0),
            // Never empty, as C++'s map never is: unconfigured, it clicks at the default tempo.
            tempo: ArcSwapOption::from_pointee(TempoMap::default()),
            meter: ArcSwapOption::empty(),
            patterns: ArcSwapOption::empty(),
            samples: ArcSwapOption::empty(),
            retired: Mutex::new(Retired::default()),
        };
        for a in SOUNDING_ACCENTS {
            s.set_sound(a, default_sound(a));
        }
        s
    }
}

/// Whether a block clicks: the count-in always (even switched off), a stopped transport never,
/// otherwise the switch for the state the transport is in.
pub fn should_click(
    enabled: bool,
    counting_in: bool,
    playing: bool,
    recording: bool,
    during_playback: bool,
    during_recording: bool,
) -> bool {
    if !playing {
        return false;
    }
    if counting_in {
        return true;
    }
    if !enabled {
        return false;
    }
    if recording {
        during_recording
    } else {
        during_playback
    }
}

impl MetronomeSettings {
    pub fn set_enabled(&self, e: bool) {
        self.enabled.store(e, Ordering::Relaxed);
    }
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
    /// Which transport states it sounds in; both off is the count-in only.
    pub fn set_run_during(&self, playback: bool, recording: bool) {
        self.during_playback.store(playback, Ordering::Relaxed);
        self.during_recording.store(recording, Ordering::Relaxed);
    }
    pub fn runs_during_playback(&self) -> bool {
        self.during_playback.load(Ordering::Relaxed)
    }
    pub fn runs_during_recording(&self) -> bool {
        self.during_recording.load(Ordering::Relaxed)
    }
    pub fn should_click(&self, counting_in: bool, playing: bool, recording: bool) -> bool {
        should_click(
            self.is_enabled(),
            counting_in,
            playing,
            recording,
            self.runs_during_playback(),
            self.runs_during_recording(),
        )
    }

    pub fn set_sound(&self, a: Accent, s: Sound) {
        let i = slot_of(a);
        self.levels[i].store(s.level.clamp(0.0, 2.0));
        self.freqs[i].store(s.hz.clamp(20.0, 12000.0));
        self.lengths[i].store(s.length_ms.clamp(1, 500), Ordering::Relaxed);
    }
    pub fn sound(&self, a: Accent) -> Sound {
        let i = slot_of(a);
        Sound {
            level: self.levels[i].load(),
            hz: self.freqs[i].load(),
            length_ms: self.lengths[i].load(Ordering::Relaxed),
        }
    }

    /// Clicks per FELT beat (1..8), so it means the same in 6/8 as in 4/4.
    pub fn set_subdivision(&self, n: i32) {
        self.subdivision.store(n.clamp(1, 8), Ordering::Relaxed);
    }
    pub fn subdivision(&self) -> i32 {
        self.subdivision.load(Ordering::Relaxed)
    }
    /// Every Nth felt beat, counted within the bar so it marks the same beats wherever playback
    /// started.
    pub fn set_stride(&self, n: i32) {
        self.stride.store(n.clamp(1, 8), Ordering::Relaxed);
    }
    pub fn stride(&self) -> i32 {
        self.stride.load(Ordering::Relaxed)
    }

    fn retired(&self) -> std::sync::MutexGuard<'_, Retired> {
        self.retired.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The tempo the clicks land on (message thread).
    pub fn set_tempo_map(&self, m: &TempoMap) {
        let old = self.tempo.swap(Some(Arc::new(m.clone())));
        self.retired().tempo = old;
    }
    /// The felt beats and downbeats (message thread).
    pub fn set_meter_map(&self, m: &MeterMap) {
        let old = self.meter.swap(Some(Arc::new(m.clone())));
        self.retired().meter = old;
    }
    /// The accent patterns, one per signature (message thread).
    pub fn set_patterns(&self, p: &PatternTable) {
        let old = self.patterns.swap(Some(Arc::new(p.clone())));
        self.retired().patterns = old;
    }
    /// The patterns the click plays, for the beat indicator and Fill with Click.
    pub fn current_patterns(&self) -> Option<PatternTable> {
        self.patterns.load_full().map(|p| (*p).clone())
    }
    /// Publish a sample set as it is.
    pub fn set_samples(&self, set: SampleSet) {
        let old = self.samples.swap(Some(Arc::new(set)));
        self.retired().samples = old;
    }
    /// Name the file each accent plays instead of its tone (none = the tone); one message per
    /// accent that could not be read, which plays the tone.
    pub fn set_sample_files(
        &self,
        files: &[Option<PathBuf>; NUM_SOUNDING_ACCENTS],
    ) -> [String; NUM_SOUNDING_ACCENTS] {
        let (set, errors) = self.retired().loader.load(files);
        self.set_samples(set);
        errors
    }
    pub fn has_sample(&self, a: Accent) -> bool {
        self.samples
            .load()
            .as_ref()
            .is_some_and(|s| s[slot_of(a)].is_some())
    }

    /// The last beat published, or `beat_in_bar == -1` before any (message thread).
    pub fn last_beat(&self) -> BeatState {
        let p = self.published_beat.load(Ordering::Acquire);
        let mut s = BeatState {
            sequence: 0,
            beat_in_bar: -1,
            beats_in_bar: 0,
            accent: Accent::Beat,
            sig: TimeSignature::default(),
        };
        if p == 0 {
            return s;
        }
        s.sequence = (p & 0xff_ffff) as u32;
        s.beat_in_bar = ((p >> 24) & 0x7f) as i32;
        s.beats_in_bar = ((p >> 31) & 0x7f) as i32;
        s.sig = TimeSignature {
            numerator: ((p >> 38) & 0x7f) as i32,
            denominator: ((p >> 45) & 0x7f) as i32,
        };
        s.accent = accent_from((p >> 52) & 0x7);
        s
    }
}

/// The audio thread's metronome: the shared settings and the voices.
pub struct Metronome {
    settings: Arc<MetronomeSettings>,
    sample_rate: f64,
    beat_sequence: u32,
    voice: ClickVoice,
    sample_voice: SampleVoice,
    sample_tail: SampleVoice,
}

#[derive(Clone, Copy)]
struct Felt {
    beat: f64,
    downbeat: bool,
}

impl Metronome {
    pub fn new(settings: Arc<MetronomeSettings>) -> Self {
        Self {
            settings,
            sample_rate: 44100.0,
            beat_sequence: 0,
            voice: ClickVoice::default(),
            sample_voice: SampleVoice::default(),
            sample_tail: SampleVoice::default(),
        }
    }

    pub fn settings(&self) -> &Arc<MetronomeSettings> {
        &self.settings
    }

    pub fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            44100.0
        };
        self.voice.prepare(self.sample_rate);
    }

    /// Make the block's last felt beat visible to the UI: one 64-bit store.
    pub fn publish_beat(&mut self, pulses: &PulseList) {
        let b = pulses.last_beat;
        if !b.valid() {
            return;
        }
        let field = |v: i32| v.clamp(0, 127) as u64;
        self.beat_sequence = (self.beat_sequence % 0xff_ffff) + 1;
        let packed = u64::from(self.beat_sequence)
            | (field(b.beat_in_bar) << 24)
            | (field(b.beats_in_bar) << 31)
            | (field(b.sig.numerator) << 38)
            | (field(b.sig.denominator) << 45)
            | (((b.accent as u64) & 0x7) << 52);
        self.settings
            .published_beat
            .store(packed, Ordering::Release);
    }

    /// The tone (or samples) for the block: the one-call form.
    pub fn render(
        &mut self,
        buffer: &mut AudioBuffer,
        block_start: SampleCount,
        bpm: f64,
        n: usize,
    ) {
        let mut pulses = PulseList::default();
        self.pulses_in_block(block_start, bpm, n, &mut pulses);
        self.render_audio(buffer, &pulses, n);
    }

    /// Which beats fall in `block_start .. block_start + n`, and where: felt beats from the meter
    /// map, their times from the tempo map (the nominal `bpm` and 4/4 when none is set), the
    /// pattern's accent per beat, the subdivision and the stride.
    pub fn pulses_in_block(
        &self,
        block_start: SampleCount,
        bpm: f64,
        n: usize,
        out: &mut PulseList,
    ) {
        out.count = 0;
        out.last_beat = BeatMark::default();
        if self.sample_rate <= 0.0 {
            return;
        }
        let tempo = self.settings.tempo.load();
        let meter = self.settings.meter.load();
        let patterns = self.settings.patterns.load();
        let tempo = tempo.as_deref().filter(|m| !m.points().is_empty());
        let meter = meter.as_deref().filter(|m| !m.points().is_empty());
        let table = patterns.as_deref();
        if tempo.is_none() && bpm <= 0.0 {
            return;
        }
        let sr = self.sample_rate;
        let spb = sr * 60.0 / bpm.max(1.0);
        let start = block_start as f64;
        let beat_to_offset = |beat: f64| match tempo {
            Some(m) => m.beat_to_time(beat) * sr - start,
            None => beat * spb - start,
        };
        let start_beat = tempo.map_or(start / spb, |m| m.time_to_beat(start / sr));
        let bpb = i64::from(BEATS_PER_BAR);
        let grid = |k: i64| Felt {
            beat: k as f64,
            downbeat: ((k % bpb) + bpb) % bpb == 0,
        };
        let pulse_from = |from: f64| match meter {
            Some(m) => {
                let p = m.pulse_at_or_after(from);
                Felt {
                    beat: p.beat,
                    downbeat: p.downbeat,
                }
            }
            None => grid((from - 1.0e-9).ceil() as i64),
        };
        let pulse_after = |b: f64| match meter {
            Some(m) => {
                let p = m.pulse_at_or_after(b + 1.0e-6);
                Felt {
                    beat: p.beat,
                    downbeat: p.downbeat,
                }
            }
            None => grid((b + 1.0e-9).floor() as i64 + 1),
        };
        let subdiv = self.settings.subdivision();
        let stride = self.settings.stride();

        // With a subdivision, start at the felt beat at or BEFORE the block: its later clicks may
        // be ahead of us.
        let mut current = pulse_from(start_beat);
        if subdiv > 1 && current.beat > start_beat + 1.0e-9 {
            current = match meter {
                Some(m) => {
                    let pos = m.position_at(start_beat);
                    let sig = m.meter_at(start_beat);
                    Felt {
                        beat: m.bar_start_beat(pos.bar)
                            + f64::from(pos.beat) * sig.beat_length_in_beats(),
                        downbeat: pos.beat == 0,
                    }
                }
                None => grid((start_beat + 1.0e-9).floor() as i64),
            };
        }

        let llround = |v: f64| v.round() as i64;
        for _walked in 0..PulseList::CAPACITY {
            if out.count >= PulseList::CAPACITY {
                return;
            }
            let beat_offset = llround(beat_to_offset(current.beat));
            if beat_offset >= n as i64 {
                return;
            }
            let next = pulse_after(current.beat);
            let span = next.beat - current.beat;
            let in_bar = match meter {
                Some(m) => m.position_at(current.beat).beat,
                None => ((((current.beat + 1.0e-9).floor() as i64) % bpb + bpb) % bpb) as i32,
            };
            let sig = meter.map_or(TimeSignature::default(), |m| m.meter_at(current.beat));
            let accent = beat_accent(table, sig, in_bar, current.downbeat);
            let play = (stride <= 1 || in_bar % stride == 0) && accent != Accent::Off;
            if beat_offset >= -1 {
                out.last_beat = BeatMark {
                    beat_in_bar: in_bar,
                    beats_in_bar: if meter.is_some() {
                        sig.beats_per_bar()
                    } else {
                        BEATS_PER_BAR
                    },
                    accent,
                    sig,
                };
            }
            let mut j = 0;
            while play && j < subdiv {
                let beat = current.beat + span * f64::from(j) / f64::from(subdiv);
                let offset = llround(beat_to_offset(beat));
                if offset >= n as i64 {
                    return;
                }
                if offset >= -1 {
                    if out.count >= PulseList::CAPACITY {
                        return;
                    }
                    out.items[out.count] = Pulse {
                        sample_offset: offset.max(0) as i32,
                        accent: if j > 0 { Accent::Subdivision } else { accent },
                    };
                    out.count += 1;
                }
                j += 1;
            }
            current = next;
        }
    }

    /// The voices over the block: a click starts at each pulse; one unfinished carries across.
    pub fn render_audio(&mut self, buffer: &mut AudioBuffer, pulses: &PulseList, n: usize) {
        let samples = self.settings.samples.load();
        let set = samples.as_deref();
        let mut next = 0;
        for i in 0..n {
            while next < pulses.count && pulses.items[next].sample_offset as usize == i {
                self.start_click(pulses.items[next].accent, set);
                next += 1;
            }
            let s =
                self.voice.next_sample() + self.sample_voice.next(set) + self.sample_tail.next(set);
            if s != 0.0 {
                for ch in 0..buffer.num_channels() {
                    buffer.add_sample(ch, i, s);
                }
            }
        }
    }

    /// Monophonic across both voices: a new click ends the last; a cut sample fades over 1 ms on
    /// the tail voice rather than stopping dead.
    fn start_click(&mut self, accent: Accent, set: Option<&SampleSet>) {
        if self.sample_voice.is_active() {
            self.sample_tail = self.sample_voice.clone();
            self.sample_tail.fade_out((0.001 * self.sample_rate) as i32);
            self.sample_voice.stop();
        }
        let sound = self.settings.sound(accent);
        let slot = slot_of(accent);
        match set.and_then(|s| s[slot].as_deref()) {
            Some(sample) => {
                self.voice.stop();
                self.sample_voice
                    .start(slot, sound.level, sample.sample_rate / self.sample_rate);
            }
            None => self
                .voice
                .start(sound.hz, sound.level, f64::from(sound.length_ms)),
        }
    }
}
