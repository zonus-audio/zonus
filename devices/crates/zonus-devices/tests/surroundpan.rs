//! Wave 2f: the Surround Pan. Its C++ tests (`Tests_SurroundPan.cpp`) as Rust assertions: the
//! layouts, the panning law as numbers, the channels by number, Link and Mirror, the ramp and the
//! LFE send. And the plan's criterion 5: the wide bus at every width the C++ allows (1 to 64),
//! every layout at each, null against the frozen C++ device; the one factory preset the 5.1 default
//! cannot play (Overhead Pair, 7.1.4's tops) at twelve channels.

use std::f32::consts::{FRAC_1_SQRT_2, PI};

use zonus_device_testkit::{Input, Instance};
use zonus_devices::surroundpan::moves::{self, LinkMode, Puck, Pucks};
use zonus_devices::surroundpan::panner::{
    DistanceLaw, Gains, Layout, Settings, Source, channel_map, gains_for, point_weight,
};

use crate::null::{BLOCK, RATE, plugin_id, rust_bundle};

fn names(l: Layout) -> String {
    l.info()
        .speakers
        .iter()
        .map(|s| s.name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A puck on the room's edge at `azimuth` degrees, positive to the LEFT (BS.2051's sense).
fn at(azimuth: f32, height: f32) -> Source {
    let r = azimuth * PI / 180.0;
    Source {
        x: -r.sin(),
        y: r.cos(),
        height,
    }
}

fn power(l: Layout, g: &Gains) -> f32 {
    g[..l.info().num_speakers()].iter().map(|x| x * x).sum()
}

fn describe(l: Layout, g: &Gains) -> String {
    l.info()
        .speakers
        .iter()
        .enumerate()
        .filter(|(i, _)| g[*i] > 1.0e-4)
        .map(|(i, s)| format!("{}={:.3}", s.name, g[i]))
        .collect::<Vec<_>>()
        .join(" ")
}

fn settings(spread: f32, center: f32, distance: DistanceLaw) -> Settings {
    Settings {
        spread_degrees: spread,
        center,
        distance,
    }
}

#[test]
fn each_layout_lists_its_channels_in_bs2051_order_and_the_lfe_fourth() {
    let (quad, s51, s514, s714) = (
        names(Layout::Quad),
        names(Layout::S51),
        names(Layout::S514),
        names(Layout::S714),
    );
    println!("{quad} | {s51} | {s514} | {s714}");
    assert_eq!(quad, "L R Ls Rs");
    assert_eq!(s51, "L R C LFE Ls Rs");
    assert_eq!(s514, "L R C LFE Ls Rs Ltf Rtf Ltr Rtr");
    assert_eq!(s714, "L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltb Rtb");
    assert_eq!(Layout::S51.info().lfe(), Some(3));
    assert_eq!(Layout::S70.info().lfe(), None);
}

#[test]
fn a_puck_at_a_loudspeaker_is_that_loudspeaker_alone_in_every_layout() {
    let mut wrong = Vec::new();
    for l in Layout::ALL {
        let info = l.info();
        for (s, spk) in info.speakers.iter().enumerate() {
            if spk.layer != 0 {
                continue;
            }
            let g = gains_for(l, at(spk.azimuth, 0.0), Settings::default());
            let ok = (g[s] - 1.0).abs() < 1.0e-4
                && (0..info.num_speakers()).all(|o| o == s || g[o] < 1.0e-4);
            if !ok {
                wrong.push(format!("{} {}: {}", info.name, spk.name, describe(l, &g)));
            }
        }
    }
    println!("wrong: {wrong:?}");
    assert!(wrong.is_empty());
}

#[test]
fn halfway_between_two_loudspeakers_each_is_at_minus_3_db() {
    let g = gains_for(Layout::S51, at(70.0, 0.0), Settings::default()); // from L (+30) to Ls (+110)
    println!("{}", describe(Layout::S51, &g));
    assert!((g[0] - FRAC_1_SQRT_2).abs() < 1.0e-3 && (g[4] - FRAC_1_SQRT_2).abs() < 1.0e-3);
}

#[test]
fn the_power_is_one_wherever_the_puck_is() {
    let mut worst = 0.0f32;
    let mut where_ = String::new();
    for l in Layout::ALL {
        for xi in 0..=8 {
            for yi in 0..=8 {
                let (x, y) = (-1.0 + 0.25 * xi as f32, -1.0 + 0.25 * yi as f32);
                for spread in [0.0, 45.0, 180.0] {
                    for h in [0.0, 0.3, 1.0] {
                        for c in [0.0, 0.5, 1.0] {
                            for law in [DistanceLaw::Even, DistanceLaw::Focused] {
                                let src = Source { x, y, height: h };
                                let e = (power(l, &gains_for(l, src, settings(spread, c, law)))
                                    - 1.0)
                                    .abs();
                                if e > worst {
                                    worst = e;
                                    where_ = format!(
                                        "{} at {x},{y} spread {spread} height {h} centre {c}",
                                        l.info().name
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!("worst power error {worst:.6} ({where_})");
    assert!(worst < 1.0e-4);
}

#[test]
fn in_the_middle_of_the_room_every_ear_loudspeaker_alike_and_nothing_to_the_lfe() {
    let g = gains_for(Layout::S51, Source::default(), Settings::default());
    println!("{}", describe(Layout::S51, &g));
    assert!((g[0] - 0.2f32.sqrt()).abs() < 1.0e-4 && (g[2] - 0.2f32.sqrt()).abs() < 1.0e-4);
    assert_eq!(g[3], 0.0);
}

#[test]
fn the_distance_law_keeps_r_or_one_minus_the_square_of_what_is_left_a_point() {
    let stray = |law| {
        let g = gains_for(
            Layout::S51,
            Source {
                x: 0.0,
                y: 0.87,
                height: 0.0,
            },
            settings(0.0, 1.0, law),
        );
        1.0 - g[2] * g[2] // everything but C
    };
    let (even, focused) = (stray(DistanceLaw::Even), stray(DistanceLaw::Focused));
    println!(
        "a puck at 0.87 in front: Even {:.1} % elsewhere, Focused {:.2} %",
        even * 100.0,
        focused * 100.0
    );
    assert!((point_weight(0.87, DistanceLaw::Even) - 0.87).abs() < 1.0e-6);
    assert!((point_weight(0.87, DistanceLaw::Focused) - 0.9831).abs() < 1.0e-4);
    assert_eq!(point_weight(0.0, DistanceLaw::Focused), 0.0);
    assert_eq!(point_weight(1.0, DistanceLaw::Focused), 1.0);
    assert!((even - 0.104).abs() < 0.002 && (focused - 0.0135).abs() < 0.001);
}

#[test]
fn spread_widens_a_point_and_an_unused_centre_makes_a_phantom() {
    let point = gains_for(Layout::S71, at(0.0, 0.0), Settings::default());
    let wide = gains_for(
        Layout::S71,
        at(0.0, 0.0),
        settings(90.0, 1.0, DistanceLaw::Even),
    );
    let lit = wide[..8].iter().filter(|&&g| g > 0.05).count();
    let phantom = gains_for(
        Layout::S51,
        at(0.0, 0.0),
        settings(0.0, 0.0, DistanceLaw::Even),
    );
    println!(
        "[{}] -> [{}]; phantom [{}]",
        describe(Layout::S71, &point),
        describe(Layout::S71, &wide),
        describe(Layout::S51, &phantom)
    );
    assert_eq!(describe(Layout::S71, &point), "C=1.000");
    assert!(lit >= 3);
    assert!(phantom[2] < 1.0e-4);
    assert!(
        (phantom[0] - FRAC_1_SQRT_2).abs() < 1.0e-3 && (phantom[1] - FRAC_1_SQRT_2).abs() < 1.0e-3
    );
}

#[test]
fn at_full_height_the_top_layer_alone_and_halfway_half_the_power_in_each() {
    let up = gains_for(Layout::S714, at(0.0, 1.0), Settings::default());
    let half = gains_for(Layout::S714, at(0.0, 0.5), Settings::default());
    let ear: f32 = half[..8].iter().map(|g| g * g).sum();
    println!("[{}] / ear {ear:.3}", describe(Layout::S714, &up));
    assert_eq!(describe(Layout::S714, &up), "Ltf=0.707 Rtf=0.707");
    assert!((ear - 0.5).abs() < 1.0e-4);
}

#[test]
fn a_loudspeaker_feeds_its_channel_by_number() {
    let show = |m: [Option<usize>; 12], n: usize| {
        m[..n]
            .iter()
            .map(|c| c.map_or("-".into(), |c| c.to_string()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let wide = show(channel_map(Layout::S714, 12), 12);
    let on_eight = show(channel_map(Layout::S51, 8), 6);
    let short = show(channel_map(Layout::S714, 6), 12);
    println!("[{wide}] [{on_eight}] [{short}]");
    assert_eq!(wide, "0 1 2 3 4 5 6 7 8 9 10 11");
    assert_eq!(on_eight, "0 1 2 3 4 5");
    assert_eq!(short, "0 1 2 3 4 5 - - - - - -");
}

#[test]
fn link_moves_the_group_whole_and_mirror_its_partner() {
    let mut p: Pucks = [Puck::default(); 8];
    p[0] = Puck {
        x: -0.5,
        y: 0.8,
        h: 0.0,
    };
    p[1] = Puck {
        x: 0.5,
        y: 0.8,
        h: 0.0,
    };
    p[2] = Puck {
        x: 0.0,
        y: -0.5,
        h: 0.0,
    };
    let show = |q: &Pucks, n: usize| {
        q[..n]
            .iter()
            .map(|p| {
                let h = if p.h > 0.0 {
                    format!("^{:.2}", p.h)
                } else {
                    String::new()
                };
                format!("{:.2},{:.2}{h}", p.x, p.y)
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let alone = moves::drag(p, 3, 0, -0.9, 0.0, LinkMode::Off);
    let linked = moves::drag(p, 3, 2, 0.0, 0.5, LinkMode::Link); // the back puck dragged 1.0 forward
    let mirror = moves::drag(p, 3, 0, -0.3, 0.2, LinkMode::Mirror);
    let third = moves::drag(p, 3, 2, 0.4, -0.4, LinkMode::Mirror); // 3's partner, 4, is not in use
    let up = moves::lift(p, 3, 1, 0.6, LinkMode::Mirror);
    println!(
        "{} | {} | {} | {} | {}",
        show(&alone, 3),
        show(&linked, 3),
        show(&mirror, 3),
        show(&third, 3),
        show(&up, 2)
    );
    assert_eq!(show(&alone, 3), "-0.90,0.00 0.50,0.80 0.00,-0.50");
    assert_eq!(show(&linked, 3), "-0.50,1.00 0.50,1.00 0.00,-0.30");
    assert_eq!(show(&mirror, 3), "-0.30,0.20 0.30,0.20 0.00,-0.50");
    assert_eq!(show(&third, 3), "-0.50,0.80 0.50,0.80 0.40,-0.40");
    assert_eq!(show(&up, 2), "-0.50,0.80^0.60 0.50,0.80^0.60");
}

/// The Rust device, `channels` wide.
fn panner(channels: u32) -> Instance {
    let mut i = rust_bundle()
        .create(&plugin_id("surroundpan"))
        .expect("the port lists the surround panner");
    assert!(i.configure_main(channels));
    i.activate(RATE, BLOCK as u32);
    i
}

fn set(i: &mut Instance, values: &[(&str, f64)]) {
    let params = i.params();
    let ids: Vec<(u32, f64)> = values
        .iter()
        .map(|(k, v)| {
            let id = params
                .iter()
                .find(|p| p.key.as_deref() == Some(*k))
                .unwrap_or_else(|| panic!("no parameter {k}"))
                .id;
            (id, *v)
        })
        .collect();
    i.set_values(&ids);
}

fn run(i: &mut Instance, main: &[Vec<f32>]) -> Vec<Vec<f32>> {
    i.run(&Input {
        main,
        sidechains: &[],
        params: &[],
        notes: &[],
        midi: &[],
    })
    .main
}

fn levels(b: &[Vec<f32>], sample: usize) -> String {
    b.iter()
        .map(|c| format!("{:.3}", c[sample]))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn the_device_rewrites_every_channel_with_the_feeds_of_its_layout() {
    let mut d = panner(6);
    set(&mut d, &[("inputs", 1.0), ("in1x", 0.0), ("in1y", 1.0)]);
    let main: Vec<Vec<f32>> = (0..6)
        .map(|c| vec![if c == 0 { 0.5 } else { 0.9 }; BLOCK])
        .collect();
    let out = run(&mut d, &main);
    println!("front: {}", levels(&out, 100));
    assert_eq!(levels(&out, 100), "0.000 0.000 0.500 0.000 0.000 0.000");

    let mut quad = panner(6);
    set(&mut quad, &[("layout", 0.0)]);
    let out = run(&mut quad, &vec![vec![0.5; BLOCK]; 6]);
    println!("quad on six: {}", levels(&out, 100));
    assert!(out[4].iter().chain(&out[5]).all(|&x| x == 0.0) && out[0][100] > 0.0);
}

#[test]
fn a_jump_from_l_to_r_crosses_in_one_block_without_a_step() {
    let mut d = panner(6);
    let (l, r) = (at(30.0, 0.0), at(-30.0, 0.0));
    set(
        &mut d,
        &[("inputs", 1.0), ("in1x", l.x.into()), ("in1y", l.y.into())],
    );
    let one: Vec<Vec<f32>> = (0..6)
        .map(|c| vec![if c == 0 { 1.0 } else { 0.0 }; BLOCK])
        .collect();
    run(&mut d, &one); // settled on L
    set(&mut d, &[("in1x", r.x.into()), ("in1y", r.y.into())]);
    let b = run(&mut d, &one); // the jump to R
    let worst = b[0]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let (first_l, last_l, last_r) = (b[0][0], b[0][BLOCK - 1], b[1][BLOCK - 1]);
    let after = run(&mut d, &one);
    println!(
        "worst step {worst:.5}, L {first_l:.3} -> {last_l:.3}, R ends at {last_r:.3}, then {:.4}",
        after[1][0]
    );
    assert!(worst <= 1.0 / BLOCK as f32 + 1.0e-5);
    assert!(first_l > 0.99 && last_l < 0.01 && last_r > 0.99 && after[1][0] > 0.999);
}

#[test]
fn the_lfe_send_passes_the_lows_cuts_the_rest_and_off_is_off() {
    let lfe_level = |hz: f32, send_db: f64| {
        let mut d = panner(6);
        set(&mut d, &[("inputs", 1.0), ("lfe", send_db)]);
        let mut peak = 0.0f32;
        for blk in 0..40 {
            let mut main = vec![vec![0.0f32; BLOCK]; 6];
            for (k, x) in main[0].iter_mut().enumerate() {
                *x = (2.0 * PI * hz * (blk * BLOCK + k) as f32 / RATE as f32).sin();
            }
            let out = run(&mut d, &main);
            if blk >= 20 {
                // past the filter's settling
                peak = out[3].iter().fold(peak, |m, x| m.max(x.abs()));
            }
        }
        20.0 * peak.max(1.0e-10).log10()
    };
    let (low, high, off) = (
        lfe_level(40.0, 0.0),
        lfe_level(1000.0, 0.0),
        lfe_level(40.0, -60.0),
    );
    println!("40 Hz {low:.2} dB, 1 kHz {high:.1} dB, off {off:.1} dB");
    assert!(low.abs() < 0.5 && high < -60.0 && off < -150.0);
}
