//! Reading a DX7 32-voice bulk dump, so a person's own patches can be played here.
//!
//! The famous ROM voices are somebody's creative work and are not shipped; what belongs to nobody is
//! the file format, a documented layout of bytes, so the reader is. Ported from
//! `devices/src/dsp/FmSysex.h`, and extended: this engine has LFOs, fixed-frequency operators and
//! transpose now, so a voice that uses them is brought across (`to_preset`) rather than reported as
//! not reproduced. What is still approximate (the LFO's rate and depth scales, the fixed-frequency
//! law) is said in `Imported::approximated`.
//!
//! The layout: 4104 bytes, `F0 43 0n 09 20 00`, 4096 bytes of data, a checksum, `F7`; 32 voices of
//! 128 bytes, each six operators of 17 bytes in the order OP6 to OP1, then 26 bytes of globals ending
//! in a ten-character name. Two published summaries disagree about the bit positions in bytes 11-13;
//! ranges settle it (detune 0..14 needs four bits, rate scaling 0..7 three, so detune is the four-bit
//! field of byte 12, and likewise byte 13).

use zonus_device_sdk::presets::PresetInfo;

pub const VOICE_BYTES: usize = 128;
pub const NUM_VOICES: usize = 32;
pub const DATA_BYTES: usize = VOICE_BYTES * NUM_VOICES;
pub const BULK_BYTES: usize = DATA_BYTES + 8;
const OPS: usize = 6;

/// One operator's parameters in the machine's own units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedOperator {
    pub rate: [i32; 4],
    pub level: [i32; 4],
    pub break_point: i32,
    pub left_depth: i32,
    pub right_depth: i32,
    pub left_curve: i32,
    pub right_curve: i32,
    pub rate_scaling: i32,
    pub detune: i32,
    pub amp_mod_sens: i32,
    pub velocity_sens: i32,
    pub output_level: i32,
    /// 0 ratio, 1 fixed.
    pub osc_mode: i32,
    pub coarse: i32,
    pub fine: i32,
}

impl Default for PackedOperator {
    fn default() -> Self {
        Self {
            rate: [99; 4],
            level: [99, 99, 99, 0],
            break_point: 0,
            left_depth: 0,
            right_depth: 0,
            left_curve: 0,
            right_curve: 0,
            rate_scaling: 0,
            detune: 7,
            amp_mod_sens: 0,
            velocity_sens: 0,
            output_level: 0,
            osc_mode: 0,
            coarse: 1,
            fine: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedVoice {
    /// Index 0 is OP1, whatever order the file used.
    pub op: [PackedOperator; OPS],
    pub pitch_rate: [i32; 4],
    pub pitch_level: [i32; 4],
    /// 0..31 in the file; 1..32 here.
    pub algorithm: i32,
    pub feedback: i32,
    pub osc_key_sync: i32,
    pub lfo_speed: i32,
    pub lfo_delay: i32,
    pub lfo_pitch_depth: i32,
    pub lfo_amp_depth: i32,
    pub lfo_sync: i32,
    pub lfo_wave: i32,
    pub lfo_pitch_mod_sens: i32,
    /// 24 is no transposition.
    pub transpose: i32,
    pub name: String,
}

impl Default for PackedVoice {
    fn default() -> Self {
        Self {
            op: [PackedOperator::default(); OPS],
            pitch_rate: [99; 4],
            pitch_level: [50; 4],
            algorithm: 0,
            feedback: 0,
            osc_key_sync: 1,
            lfo_speed: 35,
            lfo_delay: 0,
            lfo_pitch_depth: 0,
            lfo_amp_depth: 0,
            lfo_sync: 1,
            lfo_wave: 0,
            lfo_pitch_mod_sens: 0,
            transpose: 24,
            name: String::new(),
        }
    }
}

fn clamp99(v: u8) -> i32 {
    i32::from(v).clamp(0, 99)
}

/// Unpacks one 128-byte voice.
pub fn unpack_voice(data: &[u8]) -> PackedVoice {
    let mut v = PackedVoice::default();
    for slot in 0..OPS {
        // The file stores OP6 first and OP1 last: reversed here so everything downstream indexes by
        // operator number.
        let o = &mut v.op[OPS - 1 - slot];
        let b = &data[slot * 17..slot * 17 + 17];
        for i in 0..4 {
            o.rate[i] = clamp99(b[i]);
            o.level[i] = clamp99(b[4 + i]);
        }
        o.break_point = clamp99(b[8]);
        o.left_depth = clamp99(b[9]);
        o.right_depth = clamp99(b[10]);
        o.left_curve = i32::from(b[11] & 0x03);
        o.right_curve = i32::from((b[11] >> 2) & 0x03);
        o.rate_scaling = i32::from(b[12] & 0x07);
        o.detune = i32::from((b[12] >> 3) & 0x0f).clamp(0, 14);
        o.amp_mod_sens = i32::from(b[13] & 0x03);
        o.velocity_sens = i32::from((b[13] >> 2) & 0x07);
        o.output_level = clamp99(b[14]);
        o.osc_mode = i32::from(b[15] & 0x01);
        o.coarse = i32::from((b[15] >> 1) & 0x1f);
        o.fine = clamp99(b[16]);
    }
    let g = &data[102..];
    for i in 0..4 {
        v.pitch_rate[i] = clamp99(g[i]);
        v.pitch_level[i] = clamp99(g[4 + i]);
    }
    v.algorithm = i32::from(g[8] & 0x1f);
    v.feedback = i32::from(g[9] & 0x07);
    v.osc_key_sync = i32::from((g[9] >> 3) & 0x01);
    v.lfo_speed = clamp99(g[10]);
    v.lfo_delay = clamp99(g[11]);
    v.lfo_pitch_depth = clamp99(g[12]);
    v.lfo_amp_depth = clamp99(g[13]);
    v.lfo_sync = i32::from(g[14] & 0x01);
    v.lfo_wave = i32::from((g[14] >> 1) & 0x07);
    v.lfo_pitch_mod_sens = i32::from((g[14] >> 4) & 0x07);
    v.transpose = i32::from(g[15]).clamp(0, 48);
    v.name = g[16..26]
        .iter()
        .map(|c| {
            if (32..127).contains(&(c & 0x7f)) {
                (c & 0x7f) as char
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim()
        .to_string();
    v
}

/// Packs one voice into 128 bytes: for the tests, so the unpacker is checked against its own inverse
/// and not only against whatever bytes someone wrote by hand.
pub fn pack_voice(v: &PackedVoice, out: &mut [u8]) {
    for slot in 0..OPS {
        let o = &v.op[OPS - 1 - slot];
        let b = &mut out[slot * 17..slot * 17 + 17];
        for i in 0..4 {
            b[i] = o.rate[i] as u8;
            b[4 + i] = o.level[i] as u8;
        }
        b[8] = o.break_point as u8;
        b[9] = o.left_depth as u8;
        b[10] = o.right_depth as u8;
        b[11] = ((o.left_curve & 3) | ((o.right_curve & 3) << 2)) as u8;
        b[12] = ((o.rate_scaling & 7) | ((o.detune & 0x0f) << 3)) as u8;
        b[13] = ((o.amp_mod_sens & 3) | ((o.velocity_sens & 7) << 2)) as u8;
        b[14] = o.output_level as u8;
        b[15] = ((o.osc_mode & 1) | ((o.coarse & 0x1f) << 1)) as u8;
        b[16] = o.fine as u8;
    }
    let g = &mut out[102..];
    for i in 0..4 {
        g[i] = v.pitch_rate[i] as u8;
        g[4 + i] = v.pitch_level[i] as u8;
    }
    g[8] = (v.algorithm & 0x1f) as u8;
    g[9] = ((v.feedback & 7) | ((v.osc_key_sync & 1) << 3)) as u8;
    g[10] = v.lfo_speed as u8;
    g[11] = v.lfo_delay as u8;
    g[12] = v.lfo_pitch_depth as u8;
    g[13] = v.lfo_amp_depth as u8;
    g[14] = ((v.lfo_sync & 1) | ((v.lfo_wave & 7) << 1) | ((v.lfo_pitch_mod_sens & 7) << 4)) as u8;
    g[15] = v.transpose as u8;
    let name = v.name.as_bytes();
    for i in 0..10 {
        g[16 + i] = *name.get(i).unwrap_or(&b' ');
    }
}

/// The dump's checksum: the masked two's complement of the sum of the data bytes.
pub fn checksum_of(data: &[u8]) -> u8 {
    let sum: i32 = data.iter().map(|b| i32::from(*b)).sum();
    ((-sum) & 0x7f) as u8
}

#[derive(Debug, PartialEq)]
pub struct Bank {
    pub checksum_matched: bool,
    pub voices: Vec<PackedVoice>,
}

/// Reads a 32-voice bulk dump, or says why not in a sentence somebody can act on. A failed checksum
/// does not reject the file (thirty years of these were edited by hand and re-saved by tools that did
/// not recompute it); it is reported.
pub fn parse_bulk_dump(data: &[u8]) -> Result<Bank, String> {
    if data.len() < BULK_BYTES {
        return Err(format!(
            "not a 32-voice bulk dump: expected {BULK_BYTES} bytes, found {}",
            data.len()
        ));
    }
    if data[0] != 0xf0 || data[1] != 0x43 {
        return Err("not a Yamaha system-exclusive file".into());
    }
    if data[3] != 0x09 {
        return Err(format!(
            "not a 32-voice bank (format {}; a single voice is format 0)",
            data[3]
        ));
    }
    let body = &data[6..6 + DATA_BYTES];
    Ok(Bank {
        checksum_matched: checksum_of(body) == data[6 + DATA_BYTES],
        voices: (0..NUM_VOICES)
            .map(|i| unpack_voice(&body[i * VOICE_BYTES..]))
            .collect(),
    })
}

/// A voice as one of this instrument's presets, and what could only be brought across approximately.
pub struct Imported {
    pub preset: PresetInfo,
    /// A sentence each, for the person: the DX7's LFO and fixed-frequency scales are not published
    /// as exact laws, so a voice that uses them is close and not identical.
    pub approximated: Vec<String>,
}

/// The break point, counted 0..99 from A-1, as a MIDI note, clamped to what the parameter offers.
pub fn break_point_to_midi_note(break_point: i32) -> i32 {
    (21 + break_point.clamp(0, 99)).clamp(21, 108)
}

/// The voice as this instrument's parameters, by key. Nearly one to one for the operators; the
/// algorithm (stored 0..31) and the break point change units, and the LFO, the fixed-frequency
/// operators and the transpose are mapped onto the instrument's own.
pub fn to_preset(v: &PackedVoice) -> Imported {
    let mut p: Vec<(String, f64)> = Vec::new();
    let mut set = |k: String, x: f64| p.push((k, x));
    let mut approximated = Vec::new();
    set("algo".into(), f64::from(v.algorithm + 1));
    set("feedback".into(), f64::from(v.feedback));
    for i in 0..4 {
        set(format!("pr{}", i + 1), f64::from(v.pitch_rate[i]));
        set(format!("pl{}", i + 1), f64::from(v.pitch_level[i]));
    }
    // The LFO: rate on an exponential scale from about 0.06 to 50 Hz; pitch depth through the
    // sensitivity; amplitude depth through each operator's own sensitivity.
    let any_ams = v.op.iter().any(|o| o.amp_mod_sens > 0) && v.lfo_amp_depth > 0;
    let pitch = v.lfo_pitch_depth > 0 && v.lfo_pitch_mod_sens > 0;
    if pitch || any_ams {
        approximated.push("its LFO (rate and depth scales are approximate)".to_string());
        const SENS: [f64; 8] = [0.0, 0.1, 0.2, 0.4, 0.7, 1.2, 3.0, 7.0];
        let hz = 0.062 * (800.0f64).powf(f64::from(v.lfo_speed) / 99.0);
        // DX7 waves: triangle, saw down, saw up, square, sine, sample-and-hold.
        let wave = match v.lfo_wave {
            0 => 1.0,
            1 | 2 => 2.0,
            3 => 3.0,
            4 => 0.0,
            _ => 4.0,
        };
        set("lfo1wave".into(), wave);
        set("lfo1rate".into(), hz.clamp(0.05, 30.0));
        set(
            "lfo1fade".into(),
            (f64::from(v.lfo_delay) / 99.0).powi(2) * 5.0,
        );
        set("lfo1key".into(), if v.lfo_sync == 1 { 1.0 } else { 0.0 });
        if pitch {
            set(
                "lfo1pitch".into(),
                f64::from(v.lfo_pitch_depth) / 99.0
                    * SENS[v.lfo_pitch_mod_sens.clamp(0, 7) as usize],
            );
        }
    }
    if v.transpose != 24 {
        set("transpose".into(), f64::from(v.transpose - 24));
    }
    for (n, o) in v.op.iter().enumerate() {
        let id = format!("op{}", n + 1);
        set(format!("{id}level"), f64::from(o.output_level));
        set(format!("{id}coarse"), f64::from(o.coarse));
        set(format!("{id}fine"), f64::from(o.fine));
        set(format!("{id}detune"), f64::from(o.detune));
        for i in 0..4 {
            set(format!("{id}r{}", i + 1), f64::from(o.rate[i]));
            set(format!("{id}l{}", i + 1), f64::from(o.level[i]));
        }
        set(format!("{id}rs"), f64::from(o.rate_scaling));
        set(format!("{id}vs"), f64::from(o.velocity_sens));
        set(
            format!("{id}bp"),
            f64::from(break_point_to_midi_note(o.break_point)),
        );
        set(format!("{id}ld"), f64::from(o.left_depth));
        set(format!("{id}rd"), f64::from(o.right_depth));
        set(format!("{id}lc"), f64::from(o.left_curve));
        set(format!("{id}rc"), f64::from(o.right_curve));
        if o.osc_mode == 1 {
            // Fixed frequency: a decade chosen by the coarse value, a ratio of up to 9.77 by the fine.
            set(format!("{id}fixed"), 1.0);
            set(
                format!("{id}fixhz"),
                10f64.powi(o.coarse % 4) * 10f64.powf(f64::from(o.fine) / 100.0),
            );
            if !approximated.iter().any(|a: &String| a.starts_with("fixed")) {
                approximated
                    .push("fixed-frequency operators (the fine scale is approximate)".to_string());
            }
        }
        if o.amp_mod_sens > 0 && v.lfo_amp_depth > 0 {
            const AMS: [f64; 4] = [0.0, 0.33, 0.66, 1.0];
            set(
                format!("{id}ams"),
                (f64::from(v.lfo_amp_depth) * AMS[o.amp_mod_sens.clamp(0, 3) as usize]).round(),
            );
        }
    }
    Imported {
        preset: PresetInfo {
            name: if v.name.is_empty() {
                "(unnamed)".into()
            } else {
                v.name.clone()
            },
            tags: Vec::new(),
            values: p,
        },
        approximated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice() -> PackedVoice {
        let mut v = PackedVoice {
            name: "E.PIANO 1".into(),
            algorithm: 4,
            feedback: 6,
            transpose: 30,
            lfo_wave: 4,
            lfo_speed: 60,
            lfo_pitch_depth: 40,
            lfo_pitch_mod_sens: 3,
            lfo_amp_depth: 50,
            ..Default::default()
        };
        for (n, o) in v.op.iter_mut().enumerate() {
            let n = n as i32;
            *o = PackedOperator {
                rate: [90 - n, 80, 70, 60 + n],
                level: [99, 80 - n, 60, n],
                break_point: 30 + n,
                left_depth: 10 + n,
                right_depth: 20 + n,
                left_curve: n % 4,
                right_curve: (n + 1) % 4,
                rate_scaling: n % 8,
                detune: 3 + n,
                amp_mod_sens: n % 4,
                velocity_sens: (n + 2) % 8,
                output_level: 99 - 7 * n,
                osc_mode: i32::from(n == 4),
                coarse: 1 + 3 * n,
                fine: 5 * n,
            };
        }
        v
    }

    #[test]
    fn a_voice_packs_and_unpacks_to_itself() {
        let v = voice();
        let mut bytes = [0u8; VOICE_BYTES];
        pack_voice(&v, &mut bytes);
        assert_eq!(unpack_voice(&bytes), v);
        // OP6 comes first in the file.
        assert_eq!(bytes[14], v.op[5].output_level as u8);
        assert_eq!(bytes[5 * 17 + 14], v.op[0].output_level as u8);
    }

    fn dump(corrupt: bool) -> Vec<u8> {
        let mut d = vec![0xf0, 0x43, 0x00, 0x09, 0x20, 0x00];
        for _ in 0..NUM_VOICES {
            let mut b = [0u8; VOICE_BYTES];
            pack_voice(&voice(), &mut b);
            d.extend_from_slice(&b);
        }
        let sum = checksum_of(&d[6..]);
        d.push(if corrupt { sum ^ 1 } else { sum });
        d.push(0xf7);
        d
    }

    #[test]
    fn a_bulk_dump_is_read_and_a_wrong_checksum_is_reported_not_refused() {
        let bank = parse_bulk_dump(&dump(false)).unwrap();
        assert!(bank.checksum_matched && bank.voices.len() == 32 && bank.voices[31] == voice());
        assert!(!parse_bulk_dump(&dump(true)).unwrap().checksum_matched);
        assert!(
            parse_bulk_dump(&[0; 10])
                .unwrap_err()
                .contains("expected 4104 bytes")
        );
        let mut not_yamaha = dump(false);
        not_yamaha[1] = 0x41;
        assert!(parse_bulk_dump(&not_yamaha).unwrap_err().contains("Yamaha"));
        let mut single = dump(false);
        single[3] = 0;
        assert!(parse_bulk_dump(&single).unwrap_err().contains("format 0"));
    }

    #[test]
    fn a_voice_becomes_this_instruments_parameters() {
        let i = to_preset(&voice());
        let get = |k: &str| {
            i.preset
                .values
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| *v)
        };
        assert_eq!(i.preset.name, "E.PIANO 1");
        assert_eq!(get("algo"), Some(5.0), "stored 0..31, ours 1..32");
        assert_eq!(
            get("op1bp"),
            Some(51.0),
            "break point 30 counted from A-1 is note 51"
        );
        assert_eq!(get("transpose"), Some(6.0));
        assert_eq!(get("op5fixed"), Some(1.0));
        assert!(get("lfo1pitch").is_some_and(|d| d > 0.0) && get("lfo1wave") == Some(0.0));
        assert!(get("op4ams").is_some() && !i.approximated.is_empty());
        // Every key it names is one of the instrument's parameters.
        let keys: std::collections::HashSet<&str> =
            super::super::params::PARAMS.iter().map(|p| p.key).collect();
        assert!(
            i.preset
                .values
                .iter()
                .all(|(k, _)| keys.contains(k.as_str())),
            "no unknown key"
        );
    }
}
