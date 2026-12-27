//! The drivers and the microphones as data (C++ `CabVoices.h`): one chain, a different cabinet a
//! different row. A driver's resonance, band, DC resistance and sensitivity are its maker's
//! published figures; where its cone breaks up is voiced (nobody publishes it). The corners are not
//! on this table: a cabinet is a driver in a box, so RESONANCE and TOP stay on their own knobs and
//! choosing a driver never rewrites them.

/// A breakup peak: centre, Q, gain in dB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub hz: f64,
    pub q: f64,
    pub db: f64,
}

/// A twelve-inch guitar speaker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeakerVoice {
    pub name: &'static str,
    /// Published resonance, shown as a hint.
    pub documented_fs: f64,
    /// The top of the published band.
    pub documented_top_hz: f64,
    /// Published DC resistance of the 8 ohm version.
    pub re: f64,
    /// Published sensitivity, dB.
    pub sensitivity_db: f64,
    /// Impedance at resonance as a multiple of Re.
    pub impedance_peak: f64,
    pub impedance_q: f64,
    /// Voiced: nobody publishes these.
    pub breakup: [Peak; 2],
}

/// A microphone in front of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicVoice {
    pub name: &'static str,
    /// Published bottom of the band.
    pub low_hz: f64,
    /// Published top of the band.
    pub top_hz: f64,
    pub presence_hz: f64,
    pub presence_q: f64,
    pub presence_db: f64,
    /// Multiplier on the proximity effect: a figure-of-eight ribbon has much more.
    pub proximity: f64,
    pub modelled_on: &'static str,
}

const fn peak(hz: f64, q: f64, db: f64) -> Peak {
    Peak { hz, q, db }
}

#[allow(clippy::too_many_arguments)]
const fn speaker(
    name: &'static str,
    documented_fs: f64,
    documented_top_hz: f64,
    re: f64,
    sensitivity_db: f64,
    impedance_peak: f64,
    impedance_q: f64,
    breakup: [Peak; 2],
) -> SpeakerVoice {
    SpeakerVoice {
        name,
        documented_fs,
        documented_top_hz,
        re,
        sensitivity_db,
        impedance_peak,
        impedance_q,
        breakup,
    }
}

/// Celestion's published figures, plus voiced breakup.
pub const SPEAKERS: [SpeakerVoice; 5] = [
    // G12M Greenback: 75 Hz, 75-5000 Hz, 6.7 ohm, 98 dB; the earliest breakup of the family.
    speaker(
        "Vintage 25W",
        75.0,
        5000.0,
        6.7,
        98.0,
        16.0,
        3.5,
        [peak(1900.0, 2.0, 5.0), peak(3600.0, 2.5, 3.0)],
    ),
    // G12H Anniversary: 85 Hz, 6.7 ohm; a heavier magnet and a firmer bottom.
    speaker(
        "Classic 30W",
        85.0,
        5000.0,
        6.7,
        100.0,
        17.0,
        3.4,
        [peak(1500.0, 1.9, 4.0), peak(3200.0, 2.4, 2.5)],
    ),
    // Vintage 30: 75 Hz, 70-5000 Hz, 7.3 ohm, 100 dB; its forward upper midrange voiced.
    speaker(
        "Modern 60W",
        75.0,
        5000.0,
        7.3,
        100.0,
        17.0,
        3.6,
        [peak(2100.0, 2.2, 6.0), peak(4200.0, 3.0, 3.5)],
    ),
    // Seventy 80: 94 Hz, 5.6 ohm, its impedance measured (101 ohm at resonance).
    speaker(
        "Studio 80W",
        94.0,
        5000.0,
        5.6,
        97.0,
        18.0,
        3.5,
        [peak(1400.0, 1.8, 2.5), peak(3800.0, 2.6, 2.0)],
    ),
    // Celestion Gold: 75 Hz, 6.4 ohm; alnico, breaking up more gently.
    speaker(
        "Alnico",
        75.0,
        5000.0,
        6.4,
        100.0,
        15.0,
        3.2,
        [peak(1700.0, 1.6, 3.0), peak(3000.0, 2.0, 2.0)],
    ),
];

/// The four Celestion used to record their own impulse responses.
pub const MICS: [MicVoice; 4] = [
    // Shure SM57: 40 Hz - 15 kHz, a presence peak reaching 6-7 dB at 6 kHz.
    MicVoice {
        name: "Dynamic",
        low_hz: 40.0,
        top_hz: 15_000.0,
        presence_hz: 6000.0,
        presence_q: 1.1,
        presence_db: 6.5,
        proximity: 1.0,
        modelled_on: "Shure SM57",
    },
    // Sennheiser MD 421: 30 Hz - 17 kHz, a gentle upper-mid lift and a bass roll-off of its own.
    MicVoice {
        name: "Dynamic Full",
        low_hz: 90.0,
        top_hz: 17_000.0,
        presence_hz: 3200.0,
        presence_q: 0.9,
        presence_db: 2.5,
        proximity: 1.0,
        modelled_on: "Sennheiser MD 421",
    },
    // Royer R-121: virtually flat, a figure-of-eight ribbon with far more proximity effect.
    MicVoice {
        name: "Ribbon",
        low_hz: 30.0,
        top_hz: 15_000.0,
        presence_hz: 3500.0,
        presence_q: 0.7,
        presence_db: 1.0,
        proximity: 1.6,
        modelled_on: "Royer R-121",
    },
    // Neumann TLM 107: a large-diaphragm condenser, flat and extended.
    MicVoice {
        name: "Condenser",
        low_hz: 25.0,
        top_hz: 20_000.0,
        presence_hz: 11_000.0,
        presence_q: 0.8,
        presence_db: 2.0,
        proximity: 0.85,
        modelled_on: "Neumann TLM 107",
    },
];

pub const SPEAKER_NAMES: [&str; 5] = [
    SPEAKERS[0].name,
    SPEAKERS[1].name,
    SPEAKERS[2].name,
    SPEAKERS[3].name,
    SPEAKERS[4].name,
];

pub const MIC_NAMES: [&str; 4] = [MICS[0].name, MICS[1].name, MICS[2].name, MICS[3].name];

/// Driver `index`, clamped into the table (C++ `cabvoices::speaker`).
pub fn speaker_voice(index: i32) -> &'static SpeakerVoice {
    &SPEAKERS[index.clamp(0, SPEAKERS.len() as i32 - 1) as usize]
}

/// Microphone `index`, clamped into the table (C++ `cabvoices::mic`).
pub fn mic_voice(index: i32) -> &'static MicVoice {
    &MICS[index.clamp(0, MICS.len() as i32 - 1) as usize]
}
