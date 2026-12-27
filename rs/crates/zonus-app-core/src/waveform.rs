//! A clip's waveform as columns (the arithmetic half of the C++ `ArrangementView::paintWaveform`):
//! for each pixel column on screen, the min and max of the source samples it covers, per lane,
//! scaled by the clip's gain and fades, read from the media's peak summaries (`.wfc` beside the
//! project, `PeakStore`). A media file's length is the engine's (`Project::media_length_of`): no
//! waveform before the engine has opened it.
//!
//! A clip stretched or warped plays its media through a map and nothing is rendered, so its columns
//! are OUTPUT positions and the map says which source sample is heard at each ([`Warp`], C++
//! `drawWaveform`'s `warpPreview`, the same for a marker being dragged). Two deliberate departures
//! from C++: a slowed clip is drawn to its end (C++ clamped its window to the source's length, so
//! the picture stopped part-way, the bug its folder summary had fixed), and the colours stay (C++
//! dropped them because its bands described a rendered buffer; here they are the media's, the
//! domain the columns are read in).
//!
//! A summary too coarse for the zoom -- under half a bucket a column -- is answered from the audio:
//! the engine's source for the media, read at once when it is in memory (C++ `waveDetail.read`), and
//! by threads of its own when it streams from a file ([`WaveDetail`]): the summary is drawn until
//! what was asked for is here, and where it does not cover a column. Not yet: the channel modes'
//! lanes (every channel has its own until then).
//!
//! Coloured by frequency and spectrogram: the same columns,
//! each also read from the media's band levels or spectrogram ([`Tint`]) over the source range its
//! outline was read from, as a colour per column ([`Wave::colours`]) or a spectrum per column
//! ([`Wave::spectrum`], drawn as one picture by [`spectrogram_picture`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zonus_box::BoxData;
use zonus_media::peaks::{
    BandPeaks, NUM_BANDS, NUM_BINS, SpectrogramPeaks, WaveDetailRead, WaveformPeaks,
};
use zonus_media::source::AudioSourcePtr;
use zonus_model::boxtime;
use zonus_model::midi_play::fade_gain;
use zonus_model::project::Project;
use zonus_model::schema::key;
use zonus_model::time::TimeConv;

use crate::spectral_colours::{self as sc, Palette};
use crate::wave_detail::WaveDetail;

/// The thinnest a channel's lane is drawn before a clip of more than two channels folds to one
/// (`wavelanes::kMinLanePx`).
pub const MIN_LANE_PX: f32 = 10.0;

/// Whether `lanes` lanes fold into one on a waveform `height` tall (`wavelanes::fold`).
pub fn folds(lanes: usize, height: f32) -> bool {
    lanes > 2 && height < lanes as f32 * MIN_LANE_PX
}

/// One media file's summary, adopted for the source the engine plays: its frames at the rate clip
/// offsets are counted in, as the engine reported them (`Project::media_length_of`).
struct Summary {
    peaks: WaveformPeaks,
    channels: usize,
    frames: i64,
    /// What its spectral analysis goes by (`WaveformPeaks::fingerprint`), worked out once.
    fingerprint: u64,
}

/// The peak summaries of a project's media, read from its `peaks/` folder once per name.
#[derive(Default)]
pub struct PeakStore {
    by_name: HashMap<String, Option<Summary>>,
    folders: Option<PathBuf>,
    rate: f64,
    /// The sources the engine opened, by media name: what a column narrower than the summary's
    /// buckets is read from.
    sources: HashMap<String, AudioSourcePtr>,
    /// One paint's raw audio of a source in memory, its buffers kept between reads.
    detail: WaveDetailRead,
    /// The raw audio of the streamed ones, kept between paints.
    streamed: WaveDetail,
}

impl std::fmt::Debug for PeakStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeakStore")
            .field("names", &self.by_name.len())
            .finish()
    }
}

/// `peaks/<stem>.wfc` (the bundle's `sidecar_name`).
fn sidecar(peaks: &Path, media: &str) -> PathBuf {
    let stem = Path::new(media)
        .file_stem()
        .map_or_else(|| media.to_string(), |s| s.to_string_lossy().into_owned());
    peaks.join(format!("{stem}.wfc"))
}

impl PeakStore {
    /// Forgets everything when the project's folders or rate are not the ones it read from.
    pub fn follow(&mut self, project: &Project) {
        let folders = project.peaks_dir().map(Path::to_path_buf);
        // The rate clip offsets are counted in: the engine's once it runs, else the declared one.
        let rate = project.time_conv().rate();
        if folders != self.folders || rate != self.rate {
            self.by_name.clear();
            self.streamed.clear();
            self.folders = folders;
            self.rate = rate;
        }
    }

    /// A paint begins (`WaveDetail::begin_paint`).
    pub fn begin_paint(&mut self) {
        self.streamed.begin_paint();
    }

    /// Takes the audio read since the last call: whether to draw again, and whether to look again
    /// soon.
    pub fn poll_detail(&mut self) -> (bool, bool) {
        let arrived = self.streamed.poll();
        (arrived, self.streamed.pending())
    }

    /// The engine's sources by media name (`EngineHandle::kept_source`), replacing the last: what
    /// a zoom finer than the summary reads.
    pub fn set_sources(&mut self, sources: HashMap<String, AudioSourcePtr>) {
        self.sources = sources;
    }

    /// The summary of `media`, adopted for `frames` source frames; read once, adopted again when
    /// the frames change (a rate change, a relinked file).
    fn summary(&mut self, media: &str, frames: i64) -> Option<&Summary> {
        let stale = match self.by_name.get(media) {
            None => true,
            Some(s) => s.as_ref().is_some_and(|s| s.frames != frames),
        };
        if stale {
            let loaded = self.load(media, frames);
            self.by_name.insert(media.to_string(), loaded);
        }
        self.by_name.get(media)?.as_ref()
    }

    /// The sidecar, adopted for `frames`: a summary whose shape does not fit them is another
    /// file's, and draws nothing.
    fn load(&self, media: &str, frames: i64) -> Option<Summary> {
        let peaks_dir = self.folders.as_ref()?;
        let bytes = std::fs::read(sidecar(peaks_dir, media)).ok()?;
        let mut peaks = WaveformPeaks::from_bytes(&bytes)?;
        let channels = peaks.channels();
        peaks
            .adopt_for_source(channels, frames.max(0) as usize)
            .then(|| Summary {
                fingerprint: peaks.fingerprint(),
                peaks,
                channels,
                frames,
            })
    }

    /// The fingerprint the spectral analysis of `media` (`frames` long) goes by: 0 without a
    /// summary, so nothing is asked for a file the view cannot draw.
    pub fn fingerprint(&mut self, media: &str, frames: i64) -> u64 {
        if frames <= 0 {
            return 0;
        }
        self.summary(media, frames).map_or(0, |s| s.fingerprint)
    }

    /// The fingerprints of the summaries read so far, by media name: what a change of display mode
    /// can ask for without reading anything (C++ `requestSpectralAnalysis`).
    pub fn known_fingerprints(&self) -> Vec<(String, u64)> {
        self.by_name
            .iter()
            .filter_map(|(n, s)| s.as_ref().map(|s| (n.clone(), s.fingerprint)))
            .collect()
    }

    /// The columns of the audio clip `b`, shown through `window` (its own, or a drag's preview),
    /// whose media is `frames` long, for content x `from..to` (whole pixels), where `sample_at`
    /// gives the project's sample at a content x; `warp` its map when it is stretched or warped
    /// (then `window` is in output samples). None when its media has no summary or no known length.
    #[allow(clippy::too_many_arguments)]
    pub fn columns(
        &mut self,
        b: &BoxData,
        window: Window,
        frames: i64,
        from: i32,
        to: i32,
        height: f32,
        mono: bool,
        sample_at: &dyn Fn(f64) -> i64,
        tint: &Tint,
        warp: Option<&Warp>,
    ) -> Option<Wave> {
        // The file in the media folder; `sourceFile` is where it was imported from.
        let media = b.get(key::MEDIA).to_text();
        if frames <= 0 {
            return None;
        }
        let s = self.summary(&media, frames)?;
        let (start, offset, len) = (window.start, window.offset, window.length);
        let first = offset.clamp(0, s.frames);
        let looped = b.get(key::LOOP_ENABLED).to_bool();
        let reversed = b.get(key::REVERSED).to_bool();
        let warp = warp.filter(|w| w.played > 0);
        // The cycle a loop repeats: the part it names, the head anywhere in it, else the source
        // from the head on (`clip_loop`, as the engine plays it). A warped or stretched clip's is in
        // OUTPUT samples, as its window is: the engine loops what the warp plays (Rust only: C++
        // drew a looped clip unwarped, and refused it markers).
        let cycle = match warp {
            Some(w) => zonus_model::clip_loop::LoopCycle::of(
                window.loop_region,
                offset.clamp(0, w.played),
                w.played,
            ),
            None => zonus_model::clip_loop::LoopCycle::of(window.loop_region, first, s.frames),
        };
        // The window in output samples, through the map: as long as the media plays out.
        let out_first = warp.map(|w| offset.clamp(0, w.played));
        let vis = if looped {
            len.max(1)
        } else if let (Some(w), Some(of)) = (warp, out_first) {
            len.clamp(0, w.played - of)
        } else {
            len.clamp(0, s.frames - first)
        };
        if vis <= 0 || to <= from {
            return None;
        }
        let gain = window.gain;
        let curve = |k: &str| if b.has(k) { b.get(k).to_int() } else { 1 };
        let (fi, fo) = (window.fade_in, window.fade_out);
        let (fi_curve, fo_curve) = (curve(key::FADE_IN_CURVE), curve(key::FADE_OUT_CURVE));

        let one_lane = mono || folds(s.channels, height);
        let lanes: Vec<(usize, usize)> = if one_lane {
            vec![(0, s.channels)]
        } else {
            (0..s.channels).map(|c| (c, c + 1)).collect()
        };
        let mut cols = Vec::with_capacity((to - from) as usize * lanes.len());
        let mut colours = Vec::new();
        let mut spectrum = Vec::new();
        // Each column's source range and fade, first: the read below covers all of them at once.
        let mut spans = Vec::with_capacity((to - from) as usize);
        let mut edge = (sample_at(f64::from(from)) - start) as f64;
        for x in from..to {
            let this = edge;
            edge = (sample_at(f64::from(x + 1)) - start) as f64;
            let a = (this / vis as f64).clamp(0.0, 1.0);
            let bb = (edge / vis as f64).clamp(0.0, 1.0);
            let (aa, bb) = if reversed {
                (1.0 - bb, 1.0 - a)
            } else {
                (a, bb)
            };
            let (i0, mut i1) = if looped && let Some(w) = warp {
                // The output position in the cycle, then the source sample the map plays there.
                let o0 = cycle.source_at((aa * vis as f64) as i64);
                let o1 =
                    (cycle.head + cycle.unit).min(o0 + (((bb - aa) * vis as f64) as i64).max(1));
                let s0 = (w.source_at)(o0).clamp(0, s.frames);
                (s0, (w.source_at)(o1).clamp(s0, s.frames))
            } else if looped {
                let i0 = cycle.source_at((aa * vis as f64) as i64);
                (
                    i0,
                    (cycle.head + cycle.unit).min(i0 + (((bb - aa) * vis as f64) as i64).max(1)),
                )
            } else if let (Some(w), Some(of)) = (warp, out_first) {
                // Each column an output position; the map says which source sample is heard there.
                let s0 = (w.source_at)(of + (aa * vis as f64) as i64).clamp(0, s.frames);
                let s1 = (w.source_at)(of + (bb * vis as f64) as i64).clamp(s0, s.frames);
                (s0, s1)
            } else {
                (
                    s.frames.min(first + (aa * vis as f64) as i64),
                    s.frames.min(first + (bb * vis as f64) as i64),
                )
            };
            if i1 <= i0 {
                i1 = (if looped && warp.is_none() {
                    cycle.head + cycle.unit
                } else {
                    s.frames
                })
                .min(i0 + 1);
            }
            let w = a * vis as f64;
            let mut env = 1.0f32;
            if fi > 0 && w < fi as f64 {
                env *= fade_gain(fi_curve, w / fi as f64);
            }
            if fo > 0 && w > (vis - fo) as f64 {
                env *= fade_gain(fo_curve, (vis as f64 - w) / fo as f64);
            }
            spans.push((i0, i1, env));
        }
        let channels = s.channels;
        // Under half a bucket a column the summary answers several columns with one pair: the
        // audio itself. A whole column decides, never the first one drawn (C++ asked
        // `spanUsesBuckets` of that): the clip's edge cuts it short, and at any zoom a sliver of a
        // column read the whole clip. Through a map the widest span does, as the map scales it.
        let column = match warp {
            Some(_) => spans.iter().map(|t| t.1 - t.0).max().unwrap_or(0),
            None => sample_at(f64::from(from + 1)) - sample_at(f64::from(from)),
        };
        let source =
            (self.sources.get(&media)).filter(|_| !WaveformPeaks::span_uses_buckets(column));
        self.detail.reset();
        let mut streamed = None;
        match source {
            Some(src) if src.ram().is_some() => {
                let lo = spans.iter().map(|t| t.0).min().unwrap_or(0);
                let hi = spans.iter().map(|t| t.1).max().unwrap_or(0);
                self.detail.read(&**src, channels, lo, hi);
            }
            Some(src) => {
                let ranges = spans.iter().map(|t| (t.0, t.1));
                self.streamed.want(&media, src, channels, frames, ranges);
                streamed = self.streamed.of(&media);
            }
            None => {}
        }
        let (s, detail) = (self.by_name.get(&media)?.as_ref()?, &self.detail);
        for &(i0, i1, env) in &spans {
            for &(c0, c1) in &lanes {
                let (mut mn, mut mx) = (0.0f32, 0.0f32);
                for ch in c0..c1.min(s.channels) {
                    let read = match streamed {
                        Some(d) => d.min_max(ch, i0, i1, &mut mn, &mut mx),
                        None => detail.min_max(ch, i0, i1, &mut mn, &mut mx),
                    };
                    if !read {
                        let (lo, hi) = s.peaks.query(ch, i0, i1);
                        mn = mn.min(lo);
                        mx = mx.max(hi);
                    }
                }
                cols.push((
                    (mn * env * gain).clamp(-1.0, 1.0),
                    (mx * env * gain).clamp(-1.0, 1.0),
                ));
                tint.column(
                    c0..c1.min(s.channels),
                    i0,
                    i1,
                    env * gain,
                    &mut colours,
                    &mut spectrum,
                );
            }
        }
        Some(Wave {
            lanes: lanes.len(),
            channels: s.channels,
            cols,
            colours,
            spectrum,
        })
    }
}

/// A clip's map from its output to its source: what a stretched or warped clip's columns read
/// through. `played` is how long the whole media plays out (`Project::played_media_length_of`).
pub struct Warp<'a> {
    pub source_at: &'a dyn Fn(i64) -> i64,
    pub played: i64,
}

/// The part of its source a clip shows and its fades, in samples, and its gain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    pub start: i64,
    pub offset: i64,
    pub length: i64,
    pub fade_in: i64,
    pub fade_out: i64,
    pub gain: f32,
    /// The part of the source a looped clip repeats, when it names one (`boxtime::loop_region`).
    pub loop_region: Option<(i64, i64)>,
}

impl Window {
    /// The window as the box stores it.
    pub fn of(b: &BoxData, tc: &TimeConv) -> Self {
        Self {
            start: boxtime::start(b, tc),
            offset: boxtime::offset(b, tc),
            length: boxtime::length(b, tc),
            fade_in: boxtime::fade_in(b, tc),
            fade_out: boxtime::fade_out(b, tc),
            gain: crate::clip_hit::gain_of(b),
            loop_region: boxtime::loop_region(b, tc),
        }
    }
}

/// A clip's columns from its left edge on screen: `lanes` pairs (min, max) per column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wave {
    pub lanes: usize,
    /// The source's channels: more than `lanes` when they folded into one for want of height.
    pub channels: usize,
    pub cols: Vec<(f32, f32)>,
    /// Coloured by frequency: a colour (ARGB) per column per lane, as `cols`; empty otherwise.
    pub colours: Vec<u32>,
    /// A spectrogram: `NUM_BINS` shades (0..1) per column per lane, as `cols`; empty otherwise.
    pub spectrum: Vec<f32>,
}

/// What a clip's columns are read from beside their outline (C++ `WaveTint`).
pub enum Tint<'a> {
    Plain,
    /// Its media's band levels, `scale` their buckets per source sample, coloured within
    /// `lo_hz..hi_hz` in `palette`.
    Bands {
        peaks: &'a BandPeaks,
        scale: f64,
        lo_hz: f64,
        hi_hz: f64,
        palette: &'a Palette,
    },
    /// Its media's spectrogram, `scale` its frames per source sample.
    Spectrogram {
        peaks: &'a SpectrogramPeaks,
        scale: f64,
    },
}

impl Tint<'_> {
    /// One column of one lane, channels `chans`, source `i0..i1`, its gain and fade `level`.
    /// Energy adds, so a lane folding several channels is coloured by their sum.
    fn column(
        &self,
        chans: std::ops::Range<usize>,
        i0: i64,
        i1: i64,
        level: f32,
        colours: &mut Vec<u32>,
        spectrum: &mut Vec<f32>,
    ) {
        match *self {
            Tint::Plain => {}
            Tint::Bands {
                peaks,
                scale,
                lo_hz,
                hi_hz,
                palette,
            } => {
                let mut amps = [0.0f32; NUM_BANDS];
                for ch in chans {
                    let lv = peaks.query_scaled(ch, i0, i1, scale);
                    for (a, l) in amps.iter_mut().zip(lv) {
                        *a += l * l;
                    }
                }
                for a in &mut amps {
                    *a = a.sqrt();
                }
                colours.push(sc::for_bands(
                    &amps,
                    BandPeaks::LOWEST_CENTRE,
                    lo_hz,
                    hi_hz,
                    palette,
                ));
            }
            // Each bin by energy, with the clip's gain and fade in dB: a fade darkens the picture
            // as it quietens the sound.
            Tint::Spectrogram { peaks, scale } => {
                let mut energy = [0.0f64; NUM_BINS];
                let n = chans.len().max(1) as f64;
                for ch in chans {
                    let lv = peaks.query(ch, i0, i1, scale);
                    for (e, l) in energy.iter_mut().zip(lv) {
                        *e += SpectrogramPeaks::energy_from_level((l * 255.0).round() as u8);
                    }
                }
                let gain_db = 20.0 * level.max(1.0e-6).log10();
                spectrum.extend(energy.iter().map(|e| {
                    let level = SpectrogramPeaks::level_from_magnitude((e / n).sqrt());
                    sc::spectrogram_shade(f32::from(level) / 255.0, gain_db)
                }));
            }
        }
    }
}

/// A spectrogram's picture: straight-alpha RGBA rows, `width` columns by `height` rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The spectrogram columns of `wave` as one picture `height` px tall (C++ `paintSpectrogram`):
/// a pixel per row per column, high frequencies at the top of each lane on the log axis
/// `lo_hz..hi_hz`, interpolated between bins, at `alpha` (a muted clip's dims). None without
/// spectrum or room.
pub fn spectrogram_picture(
    wave: &Wave,
    height: u32,
    lo_hz: f64,
    hi_hz: f64,
    alpha: f32,
) -> Option<Picture> {
    let bins = NUM_BINS;
    let lanes = wave.lanes.max(1);
    let width = wave.spectrum.len() / (bins * lanes);
    if width == 0 || height == 0 {
        return None;
    }
    let shades: Vec<[u8; 4]> = (0..256)
        .map(|i| {
            let c = sc::for_spectrogram(i as f32 / 255.0);
            let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            [(c >> 16) as u8, (c >> 8) as u8, c as u8, a]
        })
        .collect();
    let (bin_lo, bin_span) = (
        SpectrogramPeaks::LOW_HZ.ln(),
        SpectrogramPeaks::HIGH_HZ.ln() - SpectrogramPeaks::LOW_HZ.ln(),
    );
    let lane_h = f64::from(height) / lanes as f64;
    let mut rgba = vec![0u8; width * height as usize * 4];
    for lane in 0..lanes {
        let top = (lane as f64 * lane_h).round() as usize;
        let bottom = ((lane + 1) as f64 * lane_h).round() as usize;
        for y in top..bottom.min(height as usize) {
            let frac = 1.0 - ((y - top) as f64 + 0.5) / (bottom - top).max(1) as f64;
            let hz = lo_hz * (hi_hz / lo_hz).powf(frac);
            let pos = (hz.ln() - bin_lo) / bin_span * bins as f64 - 0.5;
            let b0 = (pos.floor().max(0.0) as usize).min(bins - 1);
            let b1 = (b0 + 1).min(bins - 1);
            let t = (pos - b0 as f64).clamp(0.0, 1.0) as f32;
            for x in 0..width {
                let col = &wave.spectrum[(x * lanes + lane) * bins..][..bins];
                let v = col[b0] + (col[b1] - col[b0]) * t;
                let px = &mut rgba[(y * width + x) * 4..][..4];
                px.copy_from_slice(&shades[((v * 255.0).round() as i32).clamp(0, 255) as usize]);
            }
        }
    }
    Some(Picture {
        width: width as u32,
        height,
        rgba,
    })
}
