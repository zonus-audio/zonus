//! Render comparison: the peak difference between two renders, in dBFS.
//!
//! Reads plain RIFF/WAVE files as both sides write them for the oracle: 32-bit float or 16/24/32-bit
//! PCM, any channel count. Not a general WAV reader; `zonus-wav` will be.

pub struct Audio {
    pub sample_rate: u32,
    pub channels: usize,
    /// Interleaved samples.
    pub samples: Vec<f32>,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }
}

pub fn parse(bytes: &[u8]) -> Result<Audio, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut pos = 12;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = bytes
            .get(pos + 8..pos + 8 + size)
            .ok_or("truncated chunk")?;
        match id {
            b"fmt " => {
                let u16_at = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                let mut format = u16_at(0);
                if format == 0xFFFE && body.len() >= 26 {
                    format = u16_at(24); // WAVE_FORMAT_EXTENSIBLE: the sub-format GUID's first two bytes
                }
                fmt = Some((
                    format,
                    u16_at(2),
                    u32::from_le_bytes(body[4..8].try_into().unwrap()),
                    u16_at(14),
                ));
            }
            b"data" => {
                let (format, channels, sample_rate, bits) = fmt.ok_or("data before fmt")?;
                let samples = decode(body, format, bits)?;
                return Ok(Audio {
                    sample_rate,
                    channels: channels as usize,
                    samples,
                });
            }
            _ => {}
        }
        pos += 8 + size + (size & 1);
    }
    Err("no data chunk".into())
}

fn decode(data: &[u8], format: u16, bits: u16) -> Result<Vec<f32>, String> {
    Ok(match (format, bits) {
        (3, 32) => data
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect(),
        (1, 16) => data
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect(),
        (1, 24) => data
            .chunks_exact(3)
            .map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        (1, 32) => data
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes(c.try_into().unwrap()) as f32 / 2_147_483_648.0)
            .collect(),
        _ => return Err(format!("unsupported WAV format {format} with {bits} bits")),
    })
}

/// `20·log10(|x|)`, with silence as −∞.
pub fn dbfs(x: f64) -> f64 {
    if x == 0.0 {
        f64::NEG_INFINITY
    } else {
        20.0 * x.abs().log10()
    }
}

/// Peak absolute difference and where it is (frame, channel). Lengths and layouts must already match.
pub fn peak_difference(a: &Audio, b: &Audio) -> (f64, usize, usize) {
    let mut worst = (0.0f64, 0, 0);
    for (i, (x, y)) in a.samples.iter().zip(&b.samples).enumerate() {
        let d = (*x as f64 - *y as f64).abs();
        if d > worst.0 {
            worst = (d, i / a.channels, i % a.channels);
        }
    }
    worst
}

pub fn compare_files(first: &str, second: &str, floor_dbfs: f64) -> Result<bool, String> {
    let read = |p: &str| -> Result<Audio, String> {
        parse(&std::fs::read(p).map_err(|e| format!("{p}: {e}"))?).map_err(|e| format!("{p}: {e}"))
    };
    let (a, b) = (read(first)?, read(second)?);
    if (a.sample_rate, a.channels, a.frames()) != (b.sample_rate, b.channels, b.frames()) {
        println!(
            "render DIFFERENT SHAPE  {} Hz × {} ch × {} frames and {} Hz × {} ch × {} frames",
            a.sample_rate,
            a.channels,
            a.frames(),
            b.sample_rate,
            b.channels,
            b.frames()
        );
        return Ok(false);
    }
    let (peak, frame, channel) = peak_difference(&a, &b);
    let level = dbfs(peak);
    let ok = level <= floor_dbfs;
    println!(
        "render {}  peak difference {level:.1} dBFS (floor {floor_dbfs:.1}) at frame {frame} channel {channel}; {} frames × {} ch @ {} Hz",
        if ok { "WITHIN" } else { "OVER" },
        a.frames(),
        a.channels,
        a.sample_rate
    );
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 32-bit float WAV of interleaved `samples`.
    fn float_wav(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&3u16.to_le_bytes());
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * channels as u32 * 4).to_le_bytes());
        w.extend_from_slice(&(channels * 4).to_le_bytes());
        w.extend_from_slice(&32u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        w
    }

    #[test]
    fn reads_float_wav_back() {
        let a = parse(&float_wav(48_000, 2, &[0.5, -0.25, 1.0, 0.0])).unwrap();
        assert_eq!((a.sample_rate, a.channels, a.frames()), (48_000, 2, 2));
        assert_eq!(a.samples, vec![0.5, -0.25, 1.0, 0.0]);
    }

    #[test]
    fn peak_difference_finds_the_worst_sample_and_its_place() {
        let a = parse(&float_wav(48_000, 2, &[0.5, 0.5, 0.5, 0.5])).unwrap();
        let b = parse(&float_wav(48_000, 2, &[0.5, 0.5, 0.5, 0.5 + 1e-3])).unwrap();
        let (peak, frame, channel) = peak_difference(&a, &b);
        assert_eq!((frame, channel), (1, 1));
        let level = dbfs(peak);
        assert!(
            (level - -60.0).abs() < 0.01,
            "1e-3 is -60 dBFS, got {level}"
        );
    }

    #[test]
    fn pcm24_scales_to_unit_range() {
        let s = decode(&[0xFF, 0xFF, 0x7F, 0x00, 0x00, 0x80], 1, 24).unwrap();
        assert!(
            (s[0] - 8_388_607.0 / 8_388_608.0).abs() < 1e-7 && s[1] == -1.0,
            "{s:?}"
        );
    }
}
