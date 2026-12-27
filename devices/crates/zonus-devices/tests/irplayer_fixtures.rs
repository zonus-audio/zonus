//! The IR player's impulse-response files (`tests/data/irplayer/`): small real files, one per path
//! the reader and the device take, each made from a formula here (no third party's recording).
//! `fixtures_are_the_formulas` holds the committed files to them; with `ZONUS_WRITE_IR_FIXTURES`
//! set it writes them instead.
//!
//! | file | what it exercises |
//! |---|---|
//! | `cab-mono-48k-16bit.wav` | a cabinet: 2048 samples, mono, 16-bit PCM at the session's rate |
//! | `room-stereo-48k-24bit.wav` | a room: 0.25 s, two different channels, 24-bit PCM |
//! | `plate-mono-44k1-float.wav` | a plate stored at 44.1 kHz (32-bit float): resampled at 48 kHz |
//! | `hall-mono-8k-8bit.wav` | a 5 s hall at 8 kHz, unsigned 8-bit: longer than the 4 s a file loads |
//! | `spring-stereo-96k.aiff` | a spring in AIFF (16-bit big-endian) at 96 kHz: moved down in rate |

use std::path::{Path, PathBuf};

use zonus_devices::irplayer::audio_file::{read, wav_bytes};

pub fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/irplayer")
}

/// A deterministic white noise in [-1, 1) (a 64-bit LCG's top bits).
fn noise(seed: u64, n: usize) -> Vec<f32> {
    let mut s = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (0..n)
        .map(|_| {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((s >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        })
        .collect()
}

/// Noise decaying by 60 dB over `rt60` seconds at `rate`, `n` samples, `gain` at its start.
fn decaying(seed: u64, n: usize, rate: f64, rt60: f64, gain: f32) -> Vec<f32> {
    let per = (-6.907_755 / (rt60 * rate)) as f32;
    noise(seed, n)
        .iter()
        .enumerate()
        .map(|(i, v)| gain * v * (per * i as f32).exp())
        .collect()
}

/// A cabinet: a spike and three damped resonances.
fn cab() -> Vec<Vec<f32>> {
    let rate = 48_000.0f32;
    let mut x: Vec<f32> = (0..2048)
        .map(|i| {
            let t = i as f32 / rate;
            [
                (110.0f32, 90.0f32, 0.5f32),
                (2_300.0, 900.0, 0.35),
                (4_800.0, 2_000.0, 0.2),
            ]
            .iter()
            .map(|(hz, damp, a)| a * (std::f32::consts::TAU * hz * t).sin() * (-damp * t).exp())
            .sum::<f32>()
        })
        .collect();
    x[0] += 0.6;
    vec![x]
}

/// Every fixture: its file name, its channels, its rate, and how it is written.
pub enum Coding {
    Pcm(u16),
    Float,
    Aiff16,
}

pub struct Fixture {
    pub file: &'static str,
    pub channels: Vec<Vec<f32>>,
    pub rate: u32,
    pub coding: Coding,
}

pub fn all() -> Vec<Fixture> {
    vec![
        Fixture {
            file: "cab-mono-48k-16bit.wav",
            channels: cab(),
            rate: 48_000,
            coding: Coding::Pcm(16),
        },
        Fixture {
            file: "room-stereo-48k-24bit.wav",
            channels: vec![
                decaying(11, 12_000, 48_000.0, 0.4, 0.8),
                decaying(12, 12_000, 48_000.0, 0.3, 0.6),
            ],
            rate: 48_000,
            coding: Coding::Pcm(24),
        },
        Fixture {
            file: "plate-mono-44k1-float.wav",
            channels: vec![decaying(21, 8_820, 44_100.0, 0.25, 0.9)],
            rate: 44_100,
            coding: Coding::Float,
        },
        Fixture {
            file: "hall-mono-8k-8bit.wav",
            channels: vec![decaying(31, 40_000, 8_000.0, 6.0, 0.9)],
            rate: 8_000,
            coding: Coding::Pcm(8),
        },
        Fixture {
            file: "spring-stereo-96k.aiff",
            channels: vec![
                decaying(41, 9_600, 96_000.0, 0.15, 0.7),
                decaying(42, 9_600, 96_000.0, 0.12, 0.7),
            ],
            rate: 96_000,
            coding: Coding::Aiff16,
        },
    ]
}

/// `x` quantised to `bits` signed (as the file stores it), as an i32 at that width.
fn quantise(x: f32, bits: u16) -> i32 {
    let full = (1i64 << (bits - 1)) as f64;
    (f64::from(x) * full).round().clamp(-full, full - 1.0) as i32
}

fn wav_pcm(channels: &[Vec<f32>], rate: u32, bits: u16) -> Vec<u8> {
    let (n, frames) = (channels.len() as u16, channels[0].len());
    let size = usize::from(bits / 8);
    let data = frames * usize::from(n) * size;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&n.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(n) * size as u32).to_le_bytes());
    b.extend_from_slice(&(n * bits / 8).to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames {
        for c in channels {
            let q = quantise(c[i], bits);
            if bits == 8 {
                b.push((q + 128) as u8);
            } else {
                b.extend_from_slice(&q.to_le_bytes()[..size]);
            }
        }
    }
    b
}

/// An 80-bit extended float of a whole rate.
fn extended(rate: u32) -> [u8; 10] {
    let exp = 31 - rate.leading_zeros();
    let mantissa = u64::from(rate) << (63 - exp);
    let mut b = [0u8; 10];
    b[..2].copy_from_slice(&((16_383 + exp) as u16).to_be_bytes());
    b[2..].copy_from_slice(&mantissa.to_be_bytes());
    b
}

fn aiff16(channels: &[Vec<f32>], rate: u32) -> Vec<u8> {
    let (n, frames) = (channels.len() as u16, channels[0].len());
    let data = frames * usize::from(n) * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"FORM");
    b.extend_from_slice(&((4 + 26 + 16 + data) as u32).to_be_bytes());
    b.extend_from_slice(b"AIFFCOMM");
    b.extend_from_slice(&18u32.to_be_bytes());
    b.extend_from_slice(&n.to_be_bytes());
    b.extend_from_slice(&(frames as u32).to_be_bytes());
    b.extend_from_slice(&16u16.to_be_bytes());
    b.extend_from_slice(&extended(rate));
    b.extend_from_slice(b"SSND");
    b.extend_from_slice(&((8 + data) as u32).to_be_bytes());
    b.extend_from_slice(&[0u8; 8]);
    for i in 0..frames {
        for c in channels {
            b.extend_from_slice(&(quantise(c[i], 16) as i16).to_be_bytes());
        }
    }
    b
}

impl Fixture {
    pub fn path(&self) -> PathBuf {
        dir().join(self.file)
    }

    pub fn bytes(&self) -> Vec<u8> {
        match self.coding {
            Coding::Pcm(bits) => wav_pcm(&self.channels, self.rate, bits),
            Coding::Float => wav_bytes(&self.channels, self.rate),
            Coding::Aiff16 => aiff16(&self.channels, self.rate),
        }
    }

    /// The samples as the file holds them: quantised as it stores them.
    pub fn stored(&self) -> Vec<Vec<f32>> {
        let bits = match self.coding {
            Coding::Pcm(b) => b,
            Coding::Aiff16 => 16,
            Coding::Float => return self.channels.clone(),
        };
        let full = (1i64 << (bits - 1)) as f32;
        self.channels
            .iter()
            .map(|c| c.iter().map(|x| quantise(*x, bits) as f32 / full).collect())
            .collect()
    }
}

/// The fixture called `file`.
pub fn named(file: &str) -> Fixture {
    all()
        .into_iter()
        .find(|f| f.file == file)
        .unwrap_or_else(|| panic!("no fixture {file}"))
}

#[test]
fn fixtures_are_the_formulas() {
    let write = std::env::var_os("ZONUS_WRITE_IR_FIXTURES").is_some();
    for f in all() {
        let want = f.bytes();
        if write {
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(f.path(), &want).unwrap();
        }
        let have = std::fs::read(f.path())
            .unwrap_or_else(|e| panic!("{}: {e} (ZONUS_WRITE_IR_FIXTURES=1 writes it)", f.file));
        println!(
            "{}: {} bytes, {} channel(s) of {} at {} Hz",
            f.file,
            have.len(),
            f.channels.len(),
            f.channels[0].len(),
            f.rate
        );
        assert_eq!(have.len(), want.len(), "{}", f.file);
        let bits = match f.coding {
            Coding::Aiff16 => 16,
            Coding::Pcm(bits) => bits,
            Coding::Float => 32,
        };
        let header = have.len() - f.channels.len() * f.channels[0].len() * usize::from(bits / 8);
        assert_eq!(&have[..header], &want[..header], "{} header", f.file);

        let decoded = read(&f.path(), f64::INFINITY).unwrap();
        assert_eq!(decoded.rate, f64::from(f.rate));
        assert_eq!(decoded.channels.len(), f.channels.len());
        for (actual, expected) in decoded.channels.iter().zip(f.stored()) {
            assert_eq!(actual.len(), expected.len(), "{}", f.file);
            for (&actual, expected) in actual.iter().zip(expected) {
                // exp and sin may round differently across libm implementations.
                let tolerance = match f.coding {
                    Coding::Float => 4.0 * f32::EPSILON * expected.abs(),
                    _ => 2.0_f32.powi(1 - i32::from(bits)),
                };
                assert!(
                    (actual - expected).abs() <= tolerance,
                    "{}: {actual} instead of {expected}",
                    f.file
                );
            }
        }
    }
}
