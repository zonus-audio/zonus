//! An impulse response read from a file: WAV (PCM 8 to 32 bit, IEEE float 32 and 64, and the
//! extensible header) and AIFF / AIFF-C (big-endian PCM, `in24` among
//! it, `sowt` little-endian, `fl32` and `fl64`).
//! Integers are scaled to `[-1, 1)` by their full scale (`2^(bits - 1)`; 8-bit WAV is unsigned).
//! FLAC, which the C++ device read, is not read yet (the
//! IR player's open items).
//!
//! It reads the header and only the samples it keeps (the first [`MAX_CHANNELS`] channels of at
//! most `max_seconds`), so a long file costs what is loaded, not what it holds.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::impulse::MAX_CHANNELS;

/// A file's samples: up to two channels, planar, at the file's rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub channels: Vec<Vec<f32>>,
    pub rate: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Coding {
    /// Signed integers (unsigned at 8 bits in a WAV), little- or big-endian.
    Int {
        bits: u16,
        little: bool,
        unsigned8: bool,
    },
    Float {
        bits: u16,
        little: bool,
    },
}

impl Coding {
    fn bytes(self) -> usize {
        match self {
            Coding::Int { bits, .. } | Coding::Float { bits, .. } => usize::from(bits).div_ceil(8),
        }
    }

    fn sample(self, b: &[u8]) -> f32 {
        match self {
            Coding::Float { bits: 32, little } => {
                let a: [u8; 4] = b[..4].try_into().unwrap();
                if little {
                    f32::from_le_bytes(a)
                } else {
                    f32::from_be_bytes(a)
                }
            }
            Coding::Float { little, .. } => {
                let a: [u8; 8] = b[..8].try_into().unwrap();
                (if little {
                    f64::from_le_bytes(a)
                } else {
                    f64::from_be_bytes(a)
                }) as f32
            }
            Coding::Int {
                bits,
                little,
                unsigned8,
            } => {
                let n = usize::from(bits).div_ceil(8);
                // Assembled most significant byte first into the top of an i32.
                let mut v: u32 = 0;
                for k in 0..n {
                    let byte = if little { b[n - 1 - k] } else { b[k] };
                    v |= u32::from(byte) << (24 - 8 * k);
                }
                if unsigned8 {
                    v ^= 0x8000_0000;
                }
                (f64::from(v as i32) / 2_147_483_648.0) as f32
            }
        }
    }
}

struct Format {
    channels: usize,
    rate: f64,
    coding: Coding,
    /// Where the samples start, and how many bytes of them the file has.
    data_at: u64,
    data_len: u64,
}

fn u16_le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn u16_be(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}
fn u32_be(b: &[u8]) -> u32 {
    u32::from_be_bytes(b[..4].try_into().unwrap())
}

/// An IEEE 754 80-bit extended float, as AIFF stores its rate.
fn extended(b: &[u8]) -> f64 {
    let exp = i32::from(u16_be(&b[..2]) & 0x7fff);
    let mantissa = u64::from_be_bytes(b[2..10].try_into().unwrap());
    if exp == 0 && mantissa == 0 {
        return 0.0;
    }
    let v = mantissa as f64 * 2f64.powi(exp - 16383 - 63);
    if b[0] & 0x80 != 0 { -v } else { v }
}

/// The chunks of a RIFF or IFF file after its 12-byte header: (id, where its body starts, its
/// length), stopping at the end of the file.
fn chunks<R: Read + Seek>(
    r: &mut R,
    big: bool,
    end: u64,
) -> std::io::Result<Vec<([u8; 4], u64, u64)>> {
    let mut out = Vec::new();
    let mut at = 12u64;
    while at + 8 <= end {
        r.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 8];
        r.read_exact(&mut h)?;
        let len = u64::from(if big {
            u32_be(&h[4..])
        } else {
            u32_le(&h[4..])
        });
        out.push(([h[0], h[1], h[2], h[3]], at + 8, len.min(end - at - 8)));
        // Chunks are padded to an even length.
        at += 8 + len + (len & 1);
    }
    Ok(out)
}

fn body<R: Read + Seek>(r: &mut R, at: u64, len: u64, most: u64) -> std::io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(at))?;
    let mut b = vec![0u8; len.min(most) as usize];
    r.read_exact(&mut b)?;
    Ok(b)
}

fn wav<R: Read + Seek>(r: &mut R, end: u64) -> Result<Format, String> {
    let list = chunks(r, false, end).map_err(|e| e.to_string())?;
    let fmt = list
        .iter()
        .find(|c| &c.0 == b"fmt ")
        .ok_or("no fmt chunk")?;
    let f = body(r, fmt.1, fmt.2, 64).map_err(|e| e.to_string())?;
    if f.len() < 16 {
        return Err("a short fmt chunk".into());
    }
    let mut tag = u16_le(&f[0..]);
    let channels = usize::from(u16_le(&f[2..]));
    let rate = f64::from(u32_le(&f[4..]));
    let bits = u16_le(&f[14..]);
    // WAVE_FORMAT_EXTENSIBLE: the real format is the subformat GUID's first two bytes.
    if tag == 0xFFFE && f.len() >= 26 {
        tag = u16_le(&f[24..]);
    }
    let coding = match (tag, bits) {
        (1, 8) => Coding::Int {
            bits,
            little: true,
            unsigned8: true,
        },
        (1, 16 | 24 | 32) => Coding::Int {
            bits,
            little: true,
            unsigned8: false,
        },
        (3, 32 | 64) => Coding::Float { bits, little: true },
        _ => return Err(format!("WAV format {tag} at {bits} bits")),
    };
    let data = list
        .iter()
        .find(|c| &c.0 == b"data")
        .ok_or("no data chunk")?;
    Ok(Format {
        channels,
        rate,
        coding,
        data_at: data.1,
        data_len: data.2,
    })
}

fn aiff<R: Read + Seek>(r: &mut R, end: u64, compressed: bool) -> Result<Format, String> {
    let list = chunks(r, true, end).map_err(|e| e.to_string())?;
    let comm = list
        .iter()
        .find(|c| &c.0 == b"COMM")
        .ok_or("no COMM chunk")?;
    let c = body(r, comm.1, comm.2, 64).map_err(|e| e.to_string())?;
    if c.len() < 18 {
        return Err("a short COMM chunk".into());
    }
    let channels = usize::from(u16_be(&c[0..]));
    let bits = u16_be(&c[6..]);
    let rate = extended(&c[8..18]);
    let kind: [u8; 4] = if compressed && c.len() >= 22 {
        c[18..22].try_into().unwrap()
    } else {
        *b"NONE"
    };
    let coding = match (&kind, bits) {
        // `in24`: what Apple's own AIFF-C impulse responses are stored as.
        (b"NONE" | b"twos", 8 | 16 | 24 | 32) | (b"in24", 24) => Coding::Int {
            bits,
            little: false,
            unsigned8: false,
        },
        (b"sowt", 16 | 24 | 32) => Coding::Int {
            bits,
            little: true,
            unsigned8: false,
        },
        (b"fl32" | b"FL32", _) => Coding::Float {
            bits: 32,
            little: false,
        },
        (b"fl64" | b"FL64", _) => Coding::Float {
            bits: 64,
            little: false,
        },
        _ => {
            return Err(format!(
                "AIFF compression {} at {bits} bits",
                String::from_utf8_lossy(&kind)
            ));
        }
    };
    let ssnd = list
        .iter()
        .find(|c| &c.0 == b"SSND")
        .ok_or("no SSND chunk")?;
    let h = body(r, ssnd.1, 8, 8).map_err(|e| e.to_string())?;
    let offset = u64::from(u32_be(&h[0..]));
    let skip = (8 + offset).min(ssnd.2);
    Ok(Format {
        channels,
        rate,
        coding,
        data_at: ssnd.1 + skip,
        data_len: ssnd.2 - skip,
    })
}

/// The file at `path`, its first two channels of at most `max_seconds` (C++ `IrDevice::loadFile`:
/// `min (maxSeconds * rate, length)` frames).
pub fn read(path: &Path, max_seconds: f64) -> Result<Decoded, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let end = file.metadata().map_err(|e| e.to_string())?.len();
    let mut r = BufReader::new(file);
    let mut head = [0u8; 12];
    r.read_exact(&mut head)
        .map_err(|_| "too short for a sound file")?;
    let format = match (&head[0..4], &head[8..12]) {
        (b"RIFF", b"WAVE") => wav(&mut r, end)?,
        (b"FORM", b"AIFF") => aiff(&mut r, end, false)?,
        (b"FORM", b"AIFC") => aiff(&mut r, end, true)?,
        _ => return Err("not a WAV or AIFF file".into()),
    };
    if format.channels == 0 || !(format.rate.is_finite() && format.rate > 0.0) {
        return Err("no channels or no rate".into());
    }
    let size = format.coding.bytes();
    let frame_bytes = size * format.channels;
    let in_file = (format.data_len / frame_bytes as u64) as usize;
    let frames = in_file.min((max_seconds * format.rate) as usize);
    let bytes = body(
        &mut r,
        format.data_at,
        (frames * frame_bytes) as u64,
        u64::MAX,
    )
    .map_err(|e| e.to_string())?;
    let kept = format.channels.min(MAX_CHANNELS);
    let channels = (0..kept)
        .map(|c| {
            (0..frames)
                .map(|i| format.coding.sample(&bytes[i * frame_bytes + c * size..]))
                .collect()
        })
        .collect();
    Ok(Decoded {
        channels,
        rate: format.rate,
    })
}

/// `channels` (planar) as a WAV file of 32-bit floats at `rate`: what the tests' fixtures are
/// written with, and a way to hear what the device holds.
pub fn wav_bytes(channels: &[Vec<f32>], rate: u32) -> Vec<u8> {
    let (n, frames) = (channels.len() as u16, channels.first().map_or(0, Vec::len));
    let data = frames * usize::from(n) * 4;
    let mut b = Vec::with_capacity(44 + data);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&n.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(n) * 4).to_le_bytes());
    b.extend_from_slice(&(n * 4).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames {
        for c in channels {
            b.extend_from_slice(&c[i].to_le_bytes());
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An AIFF-C laid out as Apple's `.SDIR` responses are: FVER, a COMM that names its
    /// compression, a chunk the reader does not know, SSND.
    fn aifc(kind: &[u8; 4], bits: u16, channels: u16, samples: &[u8]) -> Vec<u8> {
        let frames = samples.len() / (usize::from(channels) * usize::from(bits / 8));
        let mut comm = Vec::new();
        comm.extend_from_slice(&channels.to_be_bytes());
        comm.extend_from_slice(&(frames as u32).to_be_bytes());
        comm.extend_from_slice(&bits.to_be_bytes());
        // 44.1 kHz as an 80-bit extended float.
        comm.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]);
        comm.extend_from_slice(kind);
        comm.extend_from_slice(b"\x03PCM");
        let sound = [&[0u8; 8], samples].concat();
        let mut b = b"FORM\0\0\0\0AIFC".to_vec();
        for (id, body) in [
            (b"FVER", &[0xa2, 0x80, 0x51, 0x40][..]),
            (b"COMM", &comm),
            (b"SDIR", b"<?xml?>"),
            (b"SSND", &sound),
        ] {
            b.extend_from_slice(id);
            b.extend_from_slice(&(body.len() as u32).to_be_bytes());
            b.extend_from_slice(body);
            if body.len() % 2 == 1 {
                b.push(0);
            }
        }
        let len = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&len.to_be_bytes());
        b
    }

    fn read_bytes(name: &str, bytes: &[u8]) -> Result<Decoded, String> {
        let file = std::env::temp_dir().join(format!("zonus-{name}-{}.SDIR", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let decoded = read(&file, 4.0);
        std::fs::remove_file(file).unwrap();
        decoded
    }

    #[test]
    fn an_aiff_c_of_in24_reads_as_big_endian_24_bit() {
        // Two stereo frames: a half and minus one, then one step up and one step down.
        let samples = [
            0x40, 0, 0, 0x80, 0, 0, //
            0, 0, 1, 0xff, 0xff, 0xff,
        ];
        let step = 1.0 / 8_388_608.0;
        let decoded = read_bytes("in24", &aifc(b"in24", 24, 2, &samples)).unwrap();
        assert_eq!(decoded.rate, 44_100.0);
        assert_eq!(decoded.channels, [vec![0.5, step], vec![-1.0, -step]]);
    }

    #[test]
    fn an_aiff_c_of_an_unknown_compression_is_refused_by_name() {
        let refused = read_bytes("ima4", &aifc(b"ima4", 16, 1, &[0; 4])).unwrap_err();
        assert!(refused.contains("ima4"), "{refused}");
    }
}
