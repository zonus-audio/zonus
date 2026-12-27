//! The metronome's pulses, its rule for when it clicks, its sounds and its samples
//! (`Tests_Metronome` "[metronome pulses]" and "[metronome run during]", the engine half of
//! `Tests_MetronomeAccents` and `Tests_MetronomeSamples`). The beat rate arithmetic
//! (`click::beatsInSpan`) is the model's and tested there.

use std::sync::Arc;

use zonus_engine::buffer::AudioBuffer;
use zonus_engine::click_sample::{Sample, SampleSet};
use zonus_engine::metronome::{Metronome, MetronomeSettings, Pulse, PulseList, should_click};
use zonus_model::click_notes::{Accent, Pattern, PatternTable, Sound};
use zonus_model::meter_map::MeterMap;
use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::{MeterPoint, TempoPoint, TimeSignature};

const SR: f64 = 48000.0;

fn sig(n: i32, d: i32) -> TimeSignature {
    TimeSignature {
        numerator: n,
        denominator: d,
    }
}

fn metronome(points: Vec<TempoPoint>, meter: TimeSignature) -> Metronome {
    let mut m = Metronome::new(Arc::new(MetronomeSettings::default()));
    m.prepare(SR);
    m.settings().set_tempo_map(&TempoMap::new(points));
    m.settings()
        .set_meter_map(&MeterMap::new(vec![MeterPoint { bar: 0, sig: meter }]));
    m
}

fn at120(meter: TimeSignature) -> Metronome {
    metronome(
        vec![TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: true,
        }],
        meter,
    )
}

/// Every pulse over `blocks` blocks, as (absolute sample, downbeat).
fn collect(m: &Metronome, block: usize, blocks: usize) -> Vec<(i64, bool)> {
    let mut out = Vec::new();
    for b in 0..blocks {
        let start = (b * block) as i64;
        let mut p = PulseList::default();
        m.pulses_in_block(start, 120.0, block, &mut p);
        out.extend(p.pulses().iter().map(|x| {
            (
                start + i64::from(x.sample_offset),
                x.accent == Accent::Downbeat,
            )
        }));
    }
    out
}

fn pulses(m: &Metronome, start: i64, n: usize) -> PulseList {
    let mut p = PulseList::default();
    m.pulses_in_block(start, 120.0, n, &mut p);
    p
}

#[test]
fn pulses_land_on_the_map() {
    let m = at120(sig(4, 4));
    let p = collect(&m, 512, 200);
    assert_eq!(
        p,
        [
            (0, true),
            (24000, false),
            (48000, false),
            (72000, false),
            (96000, true)
        ]
    );
    assert_eq!(
        pulses(&m, 23000, 1000).count,
        0,
        "the block ending at the beat holds none"
    );
    let on = pulses(&m, 24000, 1000);
    assert_eq!(
        (on.count, on.items[0].sample_offset),
        (1, 0),
        "the block starting on it holds it"
    );

    let six = at120(sig(6, 8));
    assert_eq!(
        collect(&six, 512, 141),
        [(0, true), (36000, false), (72000, true)],
        "6/8 is two felt beats"
    );

    let ramp = vec![
        TempoPoint {
            beat: 0.0,
            bpm: 120.0,
            ramp: true,
        },
        TempoPoint {
            beat: 8.0,
            bpm: 240.0,
            ramp: true,
        },
    ];
    let map = TempoMap::new(ramp.clone());
    let r = metronome(ramp, sig(4, 4));
    let p = collect(&r, 512, 400);
    assert!(p.len() >= 6);
    for (i, (s, _)) in p.iter().enumerate() {
        let want = (map.beat_to_time(i as f64) * SR).round() as i64;
        assert!(
            (s - want).abs() <= 1,
            "beat {i} at {s}, the map says {want}"
        );
    }
}

#[test]
fn the_tone_starts_where_the_pulse_says() {
    let mut m = at120(sig(4, 4));
    let p = pulses(&m, 23500, 1024);
    assert_eq!((p.count, p.items[0].sample_offset), (1, 500));
    let mut buf = AudioBuffer::new(2, 1024);
    m.render_audio(&mut buf, &p, 1024);
    let first = buf.channel(0).iter().position(|v| v.abs() > 1e-6);
    assert_eq!(
        first,
        Some(501),
        "the sine starts at phase 0, so 501 is the first audible"
    );
    let peak = buf.channel(0).iter().fold(0.0f32, |a, v| a.max(v.abs()));
    assert!(peak > 0.1, "loud: {peak}");
}

#[test]
fn subdivisions_stride_and_patterns() {
    let m = at120(sig(4, 4));
    m.settings().set_subdivision(2);
    let p = pulses(&m, 0, 48001);
    let got: Vec<(i32, Accent)> = p
        .pulses()
        .iter()
        .map(|x| (x.sample_offset, x.accent))
        .collect();
    assert_eq!(
        got,
        [
            (0, Accent::Downbeat),
            (12000, Accent::Subdivision),
            (24000, Accent::Beat),
            (36000, Accent::Subdivision),
            (48000, Accent::Beat)
        ]
    );
    let back = pulses(&m, 11800, 512);
    assert_eq!(
        back.pulses(),
        [Pulse {
            sample_offset: 200,
            accent: Accent::Subdivision
        }],
        "the previous beat's offbeat"
    );

    let six = at120(sig(6, 8));
    six.settings().set_subdivision(3);
    let p = pulses(&six, 0, 36001);
    assert_eq!(
        p.pulses()
            .iter()
            .map(|x| x.sample_offset)
            .collect::<Vec<_>>(),
        [0, 12000, 24000, 36000]
    );

    let half = at120(sig(4, 4));
    half.settings().set_stride(2);
    assert_eq!(
        collect(&half, 512, 200)
            .iter()
            .map(|p| p.0)
            .collect::<Vec<_>>(),
        [0, 48000, 96000],
        "half time"
    );

    let pat = at120(sig(4, 4));
    let mut table = PatternTable::default();
    table.set(sig(4, 4), &Pattern::parse("D.ab"));
    pat.settings().set_patterns(&table);
    let p = pulses(&pat, 0, 4 * 24000);
    let accents: Vec<Accent> = p.pulses().iter().map(|x| x.accent).collect();
    let mark = p.last_beat;
    assert_eq!(
        (accents.len(), mark.beat_in_bar, mark.beats_in_bar),
        (
            Pattern::parse("D.ab").len() - usize::from(Pattern::parse("D.ab").at(1) == Accent::Off),
            3,
            4
        ),
        "an off beat is dropped and still marked: {accents:?}"
    );
}

#[test]
fn unconfigured_it_clicks_at_the_default_tempo() {
    let mut m = Metronome::new(Arc::new(MetronomeSettings::default()));
    m.prepare(SR);
    let mut p = PulseList::default();
    m.pulses_in_block(0, 0.0, 512, &mut p);
    assert_eq!((p.count, p.items[0].sample_offset), (1, 0));
    m.pulses_in_block(24000, 0.0, 512, &mut p);
    assert_eq!(p.count, 1);
}

#[test]
fn when_it_clicks() {
    #[rustfmt::skip]
    let rows = [
        (true, false, false, false, true, true, false),
        (true, false, true, false, true, true, true),
        (true, false, true, true, true, true, true),
        (true, false, true, false, false, true, false),
        (true, false, true, true, false, true, true),
        (true, false, true, true, true, false, false),
        (true, false, true, false, true, false, true),
        (true, true, true, false, false, false, true),
        (false, true, true, false, true, true, true),
        (false, false, true, false, true, true, false),
        (false, false, true, true, true, true, false),
    ];
    for (i, (en, ci, pl, rec, dp, dr, want)) in rows.into_iter().enumerate() {
        assert_eq!(should_click(en, ci, pl, rec, dp, dr), want, "row {i}");
    }
}

fn peak_of_click(m: &mut Metronome, a: Accent) -> f32 {
    let mut p = PulseList::default();
    p.items[0] = Pulse {
        sample_offset: 0,
        accent: a,
    };
    p.count = 1;
    let mut buf = AudioBuffer::new(1, 4800);
    m.render_audio(&mut buf, &p, 4800);
    buf.channel(0).iter().fold(0.0, |x, v| x.max(v.abs()))
}

#[test]
fn each_accent_has_its_own_sound() {
    let s = MetronomeSettings::default();
    assert_eq!(
        s.sound(Accent::Downbeat),
        Sound {
            level: 0.5,
            hz: 1600.0,
            length_ms: 40
        }
    );
    assert_eq!(
        s.sound(Accent::Subdivision).level,
        0.32f32 * 0.45,
        "to the bit"
    );
    let mut m = at120(sig(4, 4));
    m.settings().set_sound(
        Accent::Beat,
        Sound {
            level: 0.3,
            hz: 1000.0,
            length_ms: 40,
        },
    );
    m.settings().set_sound(
        Accent::Subdivision,
        Sound {
            level: 0.6,
            hz: 2000.0,
            length_ms: 5,
        },
    );
    let (b, sub) = (
        peak_of_click(&mut m, Accent::Beat),
        peak_of_click(&mut m, Accent::Subdivision),
    );
    assert!(
        (b - 0.3).abs() < 0.02 && (sub - 0.6).abs() < 0.03,
        "beat {b}, subdivision {sub}"
    );
    let mut p = PulseList::default();
    p.items[0] = Pulse {
        sample_offset: 0,
        accent: Accent::Subdivision,
    };
    p.count = 1;
    let mut buf = AudioBuffer::new(1, 4800);
    m.render_audio(&mut buf, &p, 4800);
    assert!(
        buf.channel(0)[240..].iter().all(|v| *v == 0.0),
        "a 5 ms click is silent after 5 ms"
    );
}

#[test]
fn a_sample_replaces_the_tone_and_the_beat_is_published() {
    let mut m = at120(sig(4, 4));
    let mut set: SampleSet = Default::default();
    set[2] = Some(Arc::new(Sample {
        audio: vec![0.25; 100],
        sample_rate: SR,
    }));
    m.settings().set_samples(set);
    assert!(m.settings().has_sample(Accent::Beat) && !m.settings().has_sample(Accent::Downbeat));
    let mut p = PulseList::default();
    p.items[0] = Pulse {
        sample_offset: 0,
        accent: Accent::Beat,
    };
    p.count = 1;
    let mut buf = AudioBuffer::new(1, 200);
    m.render_audio(&mut buf, &p, 200);
    assert!(
        (buf.sample(0, 10) - 0.32 * 0.25).abs() < 1e-6 && buf.sample(0, 150) == 0.0,
        "the sample at the beat's level"
    );

    let errors =
        m.settings()
            .set_sample_files(&[Some("/nowhere/click.wav".into()), None, None, None]);
    assert!(errors[0].contains("missing") && errors[1].is_empty());

    assert_eq!(
        m.settings().last_beat().beat_in_bar,
        -1,
        "nothing published yet"
    );
    let p = pulses(&m, 24000, 512);
    m.publish_beat(&p);
    let b = m.settings().last_beat();
    assert_eq!(
        (b.sequence, b.beat_in_bar, b.beats_in_bar, b.sig),
        (1, 1, 4, sig(4, 4))
    );
}
