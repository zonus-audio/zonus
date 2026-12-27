//! What the project remembers about how it is LOOKED at, all view properties -- saved in the
//! bundle, never on the undo stack: the selection, zoom, loop and punch regions (`Project.cpp`) and
//! how clips draw their waveforms (`ProjectWaveformView.cpp`).

use zonus_box::{Uuid, Value, uuid_from_str, uuid_to_string};

use super::Project;
use crate::import::rpp::double_value;
use crate::schema::{key, types};

/// How a clip draws its audio. Stored by NAME, so reordering never turns a saved one into another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WaveformDisplay {
    #[default]
    Plain,
    Coloured,
    Spectrogram,
}

impl WaveformDisplay {
    fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Coloured => "coloured",
            Self::Spectrogram => "spectrogram",
        }
    }

    fn from_value(v: &Value) -> Option<Self> {
        match v.to_text().as_str() {
            "plain" => Some(Self::Plain),
            "coloured" => Some(Self::Coloured),
            "spectrogram" => Some(Self::Spectrogram),
            _ => None,
        }
    }
}

/// Which part of the spectrum a clip's spectrogram shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpectrogramRange {
    #[default]
    Full,
    Low,
    Speech,
}

/// The frequencies a coloured waveform spreads its colours over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourRange {
    pub lo_hz: f64,
    pub hi_hz: f64,
}

impl Default for ColourRange {
    fn default() -> Self {
        Self {
            lo_hz: 30.0,
            hi_hz: 16000.0,
        }
    }
}

pub const COLOUR_RANGE_MIN_HZ: f64 = 20.0;
pub const COLOUR_RANGE_MAX_HZ: f64 = 20000.0;
pub const COLOUR_RANGE_MIN_OCTAVES: f64 = 0.5;

/// The audible range, the edges at least half an octave apart.
pub fn clamped_colour_range(mut r: ColourRange) -> ColourRange {
    let gap = 2f64.powf(COLOUR_RANGE_MIN_OCTAVES);
    r.lo_hz = r
        .lo_hz
        .clamp(COLOUR_RANGE_MIN_HZ, COLOUR_RANGE_MAX_HZ / gap);
    r.hi_hz = r.hi_hz.clamp(r.lo_hz * gap, COLOUR_RANGE_MAX_HZ);
    r
}

pub fn colour_range_presets() -> Vec<(&'static str, ColourRange)> {
    let r = |lo_hz, hi_hz| ColourRange { lo_hz, hi_hz };
    vec![
        ("Full", r(30.0, 16000.0)),
        ("Low (bass, kick)", r(30.0, 1000.0)),
        ("Mid (guitar, keys, voice)", r(100.0, 5000.0)),
        ("High (strings, cymbals)", r(500.0, 16000.0)),
    ]
}

/// Whether the brightness rises with pitch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueBrightness {
    #[default]
    Even,
    Rising,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourHues {
    pub low_hue: f64,
    pub high_hue: f64,
    pub brightness: HueBrightness,
}

impl Default for ColourHues {
    fn default() -> Self {
        Self {
            low_hue: 0.0,
            high_hue: 270.0,
            brightness: HueBrightness::Even,
        }
    }
}

pub fn clamped_colour_hues(mut h: ColourHues) -> ColourHues {
    h.low_hue = h.low_hue.clamp(0.0, 360.0);
    h.high_hue = h.high_hue.clamp(0.0, 360.0);
    h
}

pub fn colour_hues_presets() -> Vec<(&'static str, f64, f64)> {
    vec![
        ("Rainbow", 0.0, 270.0),
        ("Red to blue", 0.0, 240.0),
        ("Warm to cool", 15.0, 195.0),
        ("Fire", 0.0, 58.0),
        ("Ice", 175.0, 265.0),
        ("Blue to red", 240.0, 360.0),
    ]
}

/// To nearest, a half to even.
fn round_to_int(v: f64) -> i32 {
    v.round_ties_even() as i32
}

/// "loHz-hiHz", one decimal each.
fn range_to_text(r: ColourRange) -> String {
    format!("{:.1}-{:.1}", r.lo_hz, r.hi_hz)
}

fn range_from_text(v: &Value) -> Option<ColourRange> {
    let s = v.to_text();
    let (lo, hi) = s.split_once('-')?;
    let (lo, hi) = (double_value(lo), double_value(hi));
    (lo > 0.0 && hi > lo).then(|| {
        clamped_colour_range(ColourRange {
            lo_hz: lo,
            hi_hz: hi,
        })
    })
}

fn hz_text(hz: f64) -> String {
    if hz < 1000.0 {
        return format!("{} Hz", round_to_int(hz));
    }
    let k = hz / 1000.0;
    let mut t = if k >= 10.0 {
        round_to_int(k).to_string()
    } else {
        format!("{k:.1}")
    };
    if t.ends_with(".0") {
        t.truncate(t.len() - 2);
    }
    format!("{t} kHz")
}

/// A preset's name, or "180 Hz - 3.2 kHz".
pub fn describe_colour_range(r: ColourRange) -> String {
    colour_range_presets()
        .into_iter()
        .find(|(_, p)| *p == r)
        .map_or_else(
            || format!("{} - {}", hz_text(r.lo_hz), hz_text(r.hi_hz)),
            |(n, _)| n.to_string(),
        )
}

fn hues_to_text(h: ColourHues) -> String {
    format!(
        "{:.1} {:.1} {}",
        h.low_hue,
        h.high_hue,
        if h.brightness == HueBrightness::Rising {
            "rising"
        } else {
            "even"
        }
    )
}

fn hues_from_text(v: &Value) -> Option<ColourHues> {
    let s = v.to_text();
    let parts: Vec<&str> = s.split(' ').collect();
    if parts.len() != 3 || (parts[2] != "even" && parts[2] != "rising") {
        return None;
    }
    Some(clamped_colour_hues(ColourHues {
        low_hue: double_value(parts[0]),
        high_hue: double_value(parts[1]),
        brightness: if parts[2] == "rising" {
            HueBrightness::Rising
        } else {
            HueBrightness::Even
        },
    }))
}

/// A preset's name or "15° - 195°", with ", rising".
pub fn describe_colour_hues(h: ColourHues) -> String {
    let hue = |v: f64| format!("{}\u{b0}", round_to_int(v));
    let mut text = format!("{} - {}", hue(h.low_hue), hue(h.high_hue));
    for (name, lo, hi) in colour_hues_presets() {
        if lo == h.low_hue && hi == h.high_hue {
            text = name.to_string();
        }
    }
    if h.brightness == HueBrightness::Rising {
        text + ", rising"
    } else {
        text
    }
}

impl Project {
    fn view_value_or<T>(&self, k: &str, void: T, read: impl Fn(&Value) -> T) -> T {
        let v = self.view_property(k);
        if v.is_void() { void } else { read(&v) }
    }

    fn view_samples(&self, k: &str) -> i64 {
        let tc = self.time_conv();
        self.view_value_or(k, 0, |v| tc.to_samples(v.to_double()))
    }

    // --- selection, zoom, regions -----------------------------------------------------------------

    pub fn set_view_selected_track(&mut self, track: Uuid) {
        let v = if track.is_nil() {
            String::new()
        } else {
            uuid_to_string(track)
        };
        self.set_view_property(key::VIEW_SELECTED_TRACK, v);
    }

    pub fn view_selected_track(&self) -> Uuid {
        uuid_from_str(&self.view_property(key::VIEW_SELECTED_TRACK).to_text())
    }

    pub fn set_view_zoom(&mut self, x: f64, y: f64) {
        self.set_view_property(key::VIEW_ZOOM_X, x);
        self.set_view_property(key::VIEW_ZOOM_Y, y);
    }

    /// 1 when unset.
    pub fn view_zoom(&self) -> (f64, f64) {
        (
            self.view_value_or(key::VIEW_ZOOM_X, 1.0, Value::to_double),
            self.view_value_or(key::VIEW_ZOOM_Y, 1.0, Value::to_double),
        )
    }

    pub fn set_view_waveform_mono(&mut self, mono: bool) {
        self.set_view_property(key::VIEW_WAVEFORM_MONO, mono);
    }

    /// Per channel (false) when unset.
    pub fn view_waveform_mono(&self) -> bool {
        self.view_value_or(key::VIEW_WAVEFORM_MONO, false, Value::to_bool)
    }

    pub fn set_show_master_lane(&mut self, show: bool) {
        self.set_view_property(key::VIEW_SHOW_MASTER_LANE, show);
    }

    pub fn is_master_lane_shown(&self) -> bool {
        self.view_value_or(key::VIEW_SHOW_MASTER_LANE, false, Value::to_bool)
    }

    /// Both edges are positions, stored in seconds.
    pub fn set_view_loop_region(&mut self, start: i64, end: i64, enabled: bool) {
        let tc = self.time_conv();
        self.set_view_property(key::VIEW_LOOP_START_SEC, tc.to_seconds(start));
        self.set_view_property(key::VIEW_LOOP_END_SEC, tc.to_seconds(end));
        self.set_view_property(key::VIEW_LOOP_ENABLED, enabled);
    }

    pub fn view_loop_region(&self) -> (i64, i64, bool) {
        (
            self.view_samples(key::VIEW_LOOP_START_SEC),
            self.view_samples(key::VIEW_LOOP_END_SEC),
            self.view_value_or(key::VIEW_LOOP_ENABLED, false, Value::to_bool),
        )
    }

    pub fn set_view_punch_region(&mut self, punch_in: i64, punch_out: i64, enabled: bool) {
        let tc = self.time_conv();
        self.set_view_property(key::VIEW_PUNCH_IN_SEC, tc.to_seconds(punch_in));
        self.set_view_property(key::VIEW_PUNCH_OUT_SEC, tc.to_seconds(punch_out));
        self.set_view_property(key::VIEW_PUNCH_ENABLED, enabled);
    }

    pub fn view_punch_region(&self) -> (i64, i64, bool) {
        (
            self.view_samples(key::VIEW_PUNCH_IN_SEC),
            self.view_samples(key::VIEW_PUNCH_OUT_SEC),
            self.view_value_or(key::VIEW_PUNCH_ENABLED, false, Value::to_bool),
        )
    }

    // --- waveform display -------------------------------------------------------------------------

    fn set_on_audio_clips(&mut self, clips: &[Uuid], k: &str, v: &str) {
        for &id in clips {
            if self
                .graph
                .get_box(id)
                .is_some_and(|b| b.box_type() == types::AUDIO_CLIP)
            {
                self.graph.set_view_property(id, k, v);
            }
        }
    }

    fn set_on_tracks(&mut self, tracks: &[Uuid], k: &str, v: &str) {
        for &t in tracks {
            if self.track_box(t).is_some() {
                self.graph.set_view_property(t, k, v);
            }
        }
    }

    fn box_value(&self, id: Uuid, k: &str) -> Value {
        self.graph.get_box(id).map(|b| b.get(k)).unwrap_or_default()
    }

    pub fn set_view_waveform_display(&mut self, mode: WaveformDisplay) {
        self.set_view_property(key::VIEW_WAVEFORM_DISPLAY, mode.name());
    }

    /// Plain when unset.
    pub fn view_waveform_display(&self) -> WaveformDisplay {
        WaveformDisplay::from_value(&self.view_property(key::VIEW_WAVEFORM_DISPLAY))
            .unwrap_or_default()
    }

    /// A mode of their own for these clips, or (`None`) following the project again.
    pub fn set_clip_waveform_display(&mut self, clips: &[Uuid], mode: Option<WaveformDisplay>) {
        self.set_on_audio_clips(
            clips,
            key::VIEW_WAVEFORM_DISPLAY,
            mode.map_or("", WaveformDisplay::name),
        );
    }

    pub fn clip_waveform_display(&self, clip: Uuid) -> Option<WaveformDisplay> {
        WaveformDisplay::from_value(&self.box_value(clip, key::VIEW_WAVEFORM_DISPLAY))
    }

    pub fn resolved_waveform_display(&self, clip: Uuid) -> WaveformDisplay {
        self.clip_waveform_display(clip)
            .unwrap_or_else(|| self.view_waveform_display())
    }

    pub fn set_clip_spectrogram_range(&mut self, clips: &[Uuid], range: SpectrogramRange) {
        let name = match range {
            SpectrogramRange::Low => "low",
            SpectrogramRange::Speech => "speech",
            SpectrogramRange::Full => "full",
        };
        self.set_on_audio_clips(clips, key::VIEW_SPECTROGRAM_RANGE, name);
    }

    pub fn clip_spectrogram_range(&self, clip: Uuid) -> SpectrogramRange {
        match self
            .box_value(clip, key::VIEW_SPECTROGRAM_RANGE)
            .to_text()
            .as_str()
        {
            "low" => SpectrogramRange::Low,
            "speech" => SpectrogramRange::Speech,
            _ => SpectrogramRange::Full,
        }
    }

    pub fn set_track_colour_range(&mut self, tracks: &[Uuid], range: ColourRange) {
        let text = range_to_text(clamped_colour_range(range));
        self.set_on_tracks(tracks, key::VIEW_COLOUR_RANGE, &text);
    }

    /// Full when unset.
    pub fn track_colour_range(&self, track: Uuid) -> ColourRange {
        if self.track_box(track).is_none() {
            return ColourRange::default();
        }
        range_from_text(&self.box_value(track, key::VIEW_COLOUR_RANGE)).unwrap_or_default()
    }

    pub fn set_clip_colour_range(&mut self, clips: &[Uuid], range: Option<ColourRange>) {
        let text = range.map_or(String::new(), |r| range_to_text(clamped_colour_range(r)));
        self.set_on_audio_clips(clips, key::VIEW_COLOUR_RANGE, &text);
    }

    pub fn clip_colour_range(&self, clip: Uuid) -> Option<ColourRange> {
        range_from_text(&self.box_value(clip, key::VIEW_COLOUR_RANGE))
    }

    /// The clip's own range, else its track's (nil: none, the full range).
    pub fn resolved_colour_range(&self, clip: Uuid, track: Uuid) -> ColourRange {
        self.clip_colour_range(clip).unwrap_or_else(|| {
            if track.is_nil() {
                ColourRange::default()
            } else {
                self.track_colour_range(track)
            }
        })
    }

    pub fn set_view_colour_hues(&mut self, hues: ColourHues) {
        self.set_view_property(
            key::VIEW_COLOUR_HUES,
            hues_to_text(clamped_colour_hues(hues)),
        );
    }

    /// Rainbow, even, when unset.
    pub fn view_colour_hues(&self) -> ColourHues {
        hues_from_text(&self.view_property(key::VIEW_COLOUR_HUES)).unwrap_or_default()
    }

    pub fn set_track_colour_hues(&mut self, tracks: &[Uuid], hues: Option<ColourHues>) {
        let text = hues.map_or(String::new(), |h| hues_to_text(clamped_colour_hues(h)));
        self.set_on_tracks(tracks, key::VIEW_COLOUR_HUES, &text);
    }

    pub fn track_colour_hues(&self, track: Uuid) -> Option<ColourHues> {
        self.track_box(track)?;
        hues_from_text(&self.box_value(track, key::VIEW_COLOUR_HUES))
    }

    pub fn set_clip_colour_hues(&mut self, clips: &[Uuid], hues: Option<ColourHues>) {
        let text = hues.map_or(String::new(), |h| hues_to_text(clamped_colour_hues(h)));
        self.set_on_audio_clips(clips, key::VIEW_COLOUR_HUES, &text);
    }

    pub fn clip_colour_hues(&self, clip: Uuid) -> Option<ColourHues> {
        hues_from_text(&self.box_value(clip, key::VIEW_COLOUR_HUES))
    }

    pub fn resolved_track_colour_hues(&self, track: Uuid) -> ColourHues {
        self.track_colour_hues(track)
            .unwrap_or_else(|| self.view_colour_hues())
    }

    pub fn resolved_colour_hues(&self, clip: Uuid, track: Uuid) -> ColourHues {
        self.clip_colour_hues(clip)
            .unwrap_or_else(|| self.resolved_track_colour_hues(track))
    }
}
