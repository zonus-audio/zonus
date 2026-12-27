//! FM Six's factory bank as a whole: every preset is heard, none clips, they sit at one loudness, and
//! each category behaves as its name says (a bass is low, a pad swells, a pluck dies). These are
//! gates against a broken patch, not a judgement of taste -- the sound is judged by ear, in batches
//! (`render_bank_batches`).
//!
//! Two ignored tools live here because they need the same renderer: `balance_bank` measures every
//! preset and writes the OUTPUT that evens them out (`ZONUS_BALANCE_OUT=<file>`, merged into the bank
//! by `scripts/make-fmsix-bank.py`), and `render_bank_batches` writes WAV phrases per category
//! (`ZONUS_BANK_WAV_DIR=<dir>`).

use std::collections::HashMap;
use std::fmt::Write as _;

use zonus_device_testkit::PresetInfo;

use crate::fm_features::{Key, key, rms, run};
use crate::null::{RATE, open, rust_bundle};

/// The first presets are the C++ bank's, kept as they are; they are not balanced or category-tested.
pub const LEGACY: usize = 32;
const SECOND: usize = 48_000;
/// The level every new preset is balanced to: the loudest 100 ms RMS of a C4 at velocity 100.
const TARGET_RMS: f64 = 0.10;
const TYPES: [&str; 12] = [
    "piano",
    "bell",
    "pluck",
    "bass",
    "pad",
    "strings",
    "lead",
    "organ",
    "percussion",
    "fx",
    "vocal",
    "arp",
];

pub fn bank() -> Vec<PresetInfo> {
    open(&rust_bundle(), "fmsix").factory_presets()
}

pub fn kind(p: &PresetInfo) -> &str {
    p.tags.first().map_or("", String::as_str)
}

/// Plays `keys` on a fresh FM Six set to `preset` (everything it does not list at its default, as
/// the editor applies it); the two channels.
pub fn play(preset: &PresetInfo, keys: &[Key], total: usize) -> (Vec<f32>, Vec<f32>) {
    let lib = rust_bundle();
    let mut fm = open(&lib, "fmsix");
    let ids: HashMap<String, u32> = fm
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), p.id))
        .collect();
    let values: Vec<(u32, f64)> = preset.values.iter().map(|(k, v)| (ids[k], *v)).collect();
    fm.set_values(&values);
    run(&mut fm, keys, &[], &[], total)
}

fn mono(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).map(|(a, b)| (a + b) * 0.5).collect()
}

fn peak(l: &[f32], r: &[f32]) -> f32 {
    l.iter().chain(r).fold(0.0, |m, s| m.max(s.abs()))
}

/// RMS in 50 ms steps.
fn envelope(x: &[f32]) -> Vec<f64> {
    x.chunks(SECOND / 20).map(rms).collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}

/// The preset as the measurements hear it. FM Six's arpeggiator draws its random orders from a
/// generator seeded by the clock, and the tests reach the device only
/// through the loaded bundle, so there is no seam to seed it: "Analog Arp" (Random) measured from
/// -0.7 to +1.4 dB from the common loudness over eight runs, and failed the 1.5 dB gate in full runs.
/// A preset on a random style (15 Random, 16 Random Other, 17 Random Once) is therefore measured on
/// Up (0): the same patch, notes, octaves, gate and lane, in a fixed order. The order does move the
/// measured level (the spread above), so this judges the patch on one fixed order rather than on
/// a draw; the random orders themselves are held by `tests/arp.rs` (same `zonus-arp`).
fn measured(p: &PresetInfo) -> PresetInfo {
    let mut q = p.clone();
    if value(p, "arpon", 0.0) == 1.0 && (15.0..=17.0).contains(&value(p, "arpstyle", 0.0)) {
        q.values.retain(|(k, _)| k != "arpstyle");
        q.values.push(("arpstyle".to_string(), 0.0));
    }
    q
}

/// One C4 (or the register `note`) held `hold` seconds, for `total` seconds.
fn single(p: &PresetInfo, note: i16, hold: f64, total: f64) -> (Vec<f32>, Vec<f32>) {
    play(
        &measured(p),
        &[key(0, (hold * RATE) as usize, note, 100)],
        (total * RATE) as usize,
    )
}

/// The register a category is judged and balanced in.
fn register(kind: &str) -> i16 {
    if kind == "bass" { 36 } else { 60 }
}

/// What a preset is balanced by: the loudest 100 ms of one note, in the type's register.
fn loudness(p: &PresetInfo) -> f64 {
    let (l, r) = single(p, register(kind(p)), 3.0, 4.0);
    let m = mono(&l, &r);
    m.chunks(SECOND / 10).map(rms).fold(0.0, f64::max)
}

/// The signal through a one-pole low-pass at `hz`, applied twice.
fn low_passed(x: &[f32], hz: f64) -> Vec<f32> {
    let a = 1.0 - (-std::f64::consts::TAU * hz / RATE).exp();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    x.iter()
        .map(|v| {
            s1 += a * (f64::from(*v) - s1);
            s2 += a * (s1 - s2);
            s2 as f32
        })
        .collect()
}

fn value(p: &PresetInfo, k: &str, default: f64) -> f64 {
    p.values
        .iter()
        .find(|(n, _)| n == k)
        .map_or(default, |(_, v)| *v)
}

struct Row {
    name: String,
    kind: String,
    peak: f32,
    chord_peak: f32,
    loud_db: f64,
    early: f64,
    late: f64,
    rise_ms: f64,
}

fn measure(p: &PresetInfo) -> Row {
    let note = register(kind(p));
    let (l, r) = single(p, note, 3.0, 4.0);
    let m = mono(&l, &r);
    let env = envelope(&m);
    let top50 = env.iter().copied().fold(0.0, f64::max);
    let rise = env.iter().position(|e| *e >= top50 * 0.5).unwrap_or(0);
    let top = m.chunks(SECOND / 10).map(rms).fold(0.0, f64::max);
    let chord = [note, note + 4, note + 7]
        .iter()
        .map(|k| key(0, 2 * SECOND, *k, 100))
        .collect::<Vec<_>>();
    let (cl, cr) = play(&measured(p), &chord, 4 * SECOND);
    Row {
        name: p.name.clone(),
        kind: kind(p).to_string(),
        peak: peak(&l, &r),
        chord_peak: peak(&cl, &cr),
        loud_db: db(top),
        early: top,
        late: rms(&m[SECOND * 5 / 2..SECOND * 3]),
        rise_ms: rise as f64 * 50.0,
    }
}

/// How many notes start in `x`: a 5 ms window loud after a quiet one.
fn onsets(x: &[f32]) -> usize {
    let r: Vec<f64> = x.chunks(240).map(rms).collect();
    let top = r.iter().copied().fold(0.0, f64::max);
    (1..r.len())
        .filter(|i| r[*i] > 0.3 * top && r[i - 1] <= 0.3 * top)
        .count()
        + usize::from(r.first().is_some_and(|v| *v > 0.3 * top))
}

fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    for r in rows {
        let _ = writeln!(
            out,
            "{:<24} {:<10} loud {:6.1} dB  peak {:.2}  chord {:.2}  rise {:4.0} ms  late/early {:6.1} dB",
            r.name,
            r.kind,
            r.loud_db,
            r.peak,
            r.chord_peak,
            r.rise_ms,
            db(r.late) - db(r.early)
        );
    }
    out
}

#[test]
fn the_bank_is_filed_by_type_and_every_name_is_unique() {
    let bank = bank();
    println!("{} presets", bank.len());
    assert!(bank.len() >= 200, "a bank of 200 or more");
    let mut names: Vec<&str> = bank.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), bank.len(), "no two presets share a name");
    let mut count: HashMap<&str, usize> = HashMap::new();
    for p in &bank {
        assert!(TYPES.contains(&kind(p)), "{:?} has a type tag", p.name);
        assert!(
            p.tags.len() >= 2,
            "{:?} has a type and at least one character",
            p.name
        );
        *count.entry(kind(p)).or_default() += 1;
    }
    for t in TYPES {
        println!("{t}: {}", count.get(t).copied().unwrap_or(0));
        assert!(
            count.get(t).copied().unwrap_or(0) >= 12,
            "the {t} category has at least a dozen presets"
        );
    }
    // Every key of every preset is a parameter, in range.
    let lib = rust_bundle();
    let fm = open(&lib, "fmsix");
    let specs: HashMap<String, (f64, f64)> = fm
        .params()
        .into_iter()
        .map(|p| (p.key.unwrap(), (p.min, p.max)))
        .collect();
    for p in &bank {
        for (k, v) in &p.values {
            let (lo, hi) = specs
                .get(k)
                .unwrap_or_else(|| panic!("{:?}: no parameter {k}", p.name));
            assert!(
                (*lo..=*hi).contains(v),
                "{:?}: {k} = {v} outside {lo}..{hi}",
                p.name
            );
        }
    }
}

#[test]
fn every_new_preset_is_heard_does_not_clip_and_sits_at_the_common_loudness() {
    let bank = bank();
    let rows: Vec<Row> = bank[LEGACY..].iter().map(measure).collect();
    print!("{}", table(&rows));
    let mut bad = Vec::new();
    for r in &rows {
        if r.early < 0.003 {
            bad.push(format!("{}: nearly silent ({:.1} dB)", r.name, r.loud_db));
        }
        if r.peak > 1.0 || r.chord_peak > 1.0 {
            bad.push(format!(
                "{}: clips (note {:.2}, chord {:.2})",
                r.name, r.peak, r.chord_peak
            ));
        }
        let off = r.loud_db - db(TARGET_RMS);
        if off.abs() > 1.5 {
            bad.push(format!("{}: {off:+.1} dB from the common loudness", r.name));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A preset whose name says Slow or Fast and has the rotary on turns it at that speed
/// (`ROTARY_SPEEDS` in `fm/params.rs`: 0 Stop, 1 Slow, 2 Fast).
#[test]
fn a_rotary_preset_named_slow_or_fast_turns_at_that_speed() {
    let mut bad = Vec::new();
    let mut checked = 0;
    for p in &bank() {
        if value(p, "rotmix", 0.0) <= 0.0 {
            continue;
        }
        let want = if p.name.contains("Slow") {
            1.0
        } else if p.name.contains("Fast") {
            2.0
        } else {
            continue;
        };
        let got = value(p, "rotspeed", 1.0);
        println!("{:<24} rotspeed {got} (want {want})", p.name);
        checked += 1;
        if got != want {
            bad.push(format!("{}: rotspeed {got}, its name says {want}", p.name));
        }
    }
    assert!(checked >= 2, "the bank has rotary presets named Slow and Fast");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_category_behaves_as_its_name_says() {
    let bank = bank();
    let mut bad = Vec::new();
    for p in &bank[LEGACY..] {
        let row = measure(p);
        let ratio = row.late / row.early.max(1e-9);
        let name = &p.name;
        let arpeggiated = value(p, "arpon", 0.0) == 1.0;
        match kind(p) {
            // An arpeggiated one keeps playing its figure while the key is down: notes start again
            // and again.
            "arp" if arpeggiated => {
                let starts = onsets(&mono(&single(p, 60, 2.0, 2.0).0, &single(p, 60, 2.0, 2.0).1));
                if starts < 4 {
                    bad.push(format!("{name}: an arpeggio of {starts} notes in two seconds"));
                }
            }
            // They die away while the key is still down.
            "piano" | "bell" | "pluck" | "percussion" | "arp" if ratio > 0.5 => {
                bad.push(format!("{name}: still {ratio:.2} of its peak at 2.5 s"))
            }
            "percussion" if ratio > 0.1 => {
                bad.push(format!(
                    "{name}: a drum still {ratio:.2} of its peak at 2.5 s"
                ));
            }
            // They carry on for as long as the key is held.
            "pad" | "strings" | "organ" | "vocal" if ratio < 0.25 => {
                bad.push(format!("{name}: only {ratio:.2} of its peak after 2.5 s"));
            }
            "bass" => {
                let (l, r) = single(p, 36, 1.5, 2.0);
                let m = mono(&l, &r);
                let low = rms(&low_passed(&m[SECOND / 10..], 300.0));
                let all = rms(&m[SECOND / 10..]);
                if low < 0.6 * all {
                    bad.push(format!(
                        "{name}: only {:.2} of its level is below 300 Hz",
                        low / all
                    ));
                }
            }
            "lead" if value(p, "mode", 0.0) == 0.0 => {
                bad.push(format!("{name}: a lead that is polyphonic"));
            }
            _ => {}
        }
        match kind(p) {
            "pad" if row.rise_ms < 40.0 => {
                bad.push(format!("{name}: swells in {} ms only", row.rise_ms));
            }
            "piano" | "pluck" | "percussion" | "bell" | "arp" if row.rise_ms > 100.0 => {
                bad.push(format!("{name}: takes {} ms to speak", row.rise_ms));
            }
            "vocal" if value(p, "fltmode", 0.0) == 0.0 && value(p, "op1fixed", 0.0) == 0.0 => {
                bad.push(format!(
                    "{name}: a vocal with no formant filter or fixed operator"
                ));
            }
            _ => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_first_presets_preserve_the_original_seed_bank() {
    let bank = bank();
    let seed: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/presets/fmsix-seed.json")).unwrap();
    let list = seed["presets"].as_array().unwrap();
    assert_eq!(list.len(), LEGACY, "the reference bank has its 32");
    for (i, c) in list.iter().enumerate() {
        let ours = &bank[i];
        assert_eq!(ours.name, c["name"].as_str().unwrap());
        for (k, v) in c["params"].as_object().unwrap() {
            let want = v.as_f64().unwrap();
            assert!(
                (value(ours, k, f64::NAN) - want).abs() < 1e-6,
                "{:?}: {k} is {} not {want}",
                ours.name,
                value(ours, k, f64::NAN)
            );
        }
    }
}

/// Tool: the OUTPUT that brings every new preset to `TARGET_RMS`, as `{ "name": output }`.
#[test]
#[ignore = "a tool: set ZONUS_BALANCE_OUT"]
fn balance_bank() {
    let Some(out) = std::env::var_os("ZONUS_BALANCE_OUT") else {
        panic!("set ZONUS_BALANCE_OUT to the file to write");
    };
    let mut bank = bank();
    let mut map = serde_json::Map::new();
    for p in bank.iter_mut().skip(LEGACY) {
        let mut output = value(p, "output", 0.7);
        // A compressor or a drive in the rack bends the curve, so iterate until it settles.
        for _ in 0..8 {
            set(p, "output", output);
            let measured = loudness(p);
            // Settled: leave the output as it is, so a rerun does not churn the file.
            if (measured / TARGET_RMS).log10().abs() < 0.05 / 20.0 {
                break;
            }
            output = (output * TARGET_RMS / measured.max(1e-6)).clamp(0.02, 2.0);
        }
        set(p, "output", output);
        // The chord adds up: pull the level down until it leaves room.
        for _ in 0..8 {
            let note = register(kind(p));
            let chord = [note, note + 4, note + 7]
                .iter()
                .map(|k| key(0, SECOND, *k, 100))
                .collect::<Vec<_>>();
            let (l, r) = play(p, &chord, 2 * SECOND);
            if peak(&l, &r) <= 0.95 {
                break;
            }
            output *= 0.9;
            set(p, "output", output);
        }
        println!("{:<24} output {:.4}", p.name, value(p, "output", 0.7));
        map.insert(
            p.name.clone(),
            serde_json::json!((value(p, "output", 0.7) * 10_000.0).round() / 10_000.0),
        );
    }
    std::fs::write(out, serde_json::to_string_pretty(&map).unwrap() + "\n").unwrap();
}

fn set(p: &mut PresetInfo, k: &str, v: f64) {
    match p.values.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 = v,
        None => p.values.push((k.to_string(), v)),
    }
}

/// Tool: one WAV per preset (a note, a gap, a chord, the tail), in a folder per category.
#[test]
#[ignore = "a tool: set ZONUS_BANK_WAV_DIR"]
fn render_bank_batches() {
    let Some(dir) = std::env::var_os("ZONUS_BANK_WAV_DIR") else {
        panic!("set ZONUS_BANK_WAV_DIR to the folder to write");
    };
    let dir = std::path::PathBuf::from(dir);
    for (i, p) in bank().iter().enumerate() {
        let note = register(kind(p));
        let keys = [
            key(0, SECOND * 3 / 2, note, 100),
            key(SECOND * 2, SECOND * 4, note, 100),
            key(SECOND * 2, SECOND * 4, note + 4, 100),
            key(SECOND * 2, SECOND * 4, note + 7, 100),
        ];
        let (l, r) = play(p, &keys, SECOND * 7);
        let folder = dir.join(kind(p));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{:03} {}.wav", i, p.name.replace(['/', ':'], "-")));
        std::fs::write(file, wav(&l, &r)).unwrap();
    }
}

fn wav(l: &[f32], r: &[f32]) -> Vec<u8> {
    let data = l.len() * 4;
    let mut out = Vec::with_capacity(44 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for (a, b) in l.iter().zip(r) {
        for s in [a, b] {
            out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
    }
    out
}
