//! Wave 2g: the amp's tone stack, its C++ tests ported (`Tests_Amp.cpp`, `runAmpTests`). A passive
//! network with known component values has a correct answer, so it is checked three ways that share
//! no code: the state space derived from the netlist, an independent complex nodal solve of the
//! same circuit, and the running filter measured with sines; then against TSC-in-the-Web (Duncan
//! Munro's Tone Stack Calculator: mesh-current analysis, solved symbolically), every stack but
//! "Classic", which has no published reference.

use zonus_devices::amp::tone_stack::{self, Knob, ToneStack, ToneStackDesign};
use zonus_devices::amp::tone_stacks;
use zonus_devices::speaker_load::Complex;

const SR: f64 = 48_000.0;

/// An independent solution of the same circuit: the complex nodal matrix at one frequency, built
/// straight from the component list and solved. Shares nothing with `derive` but the values.
fn nodal_response(p: &ToneStackDesign, t: f32, m: f32, l: f32, hz: f64) -> Complex {
    const N: usize = tone_stack::MAX_NODES;
    let s = Complex::new(0.0, std::f64::consts::TAU * hz);
    // The clamp the implementation uses, so the cross-check stays sharp at the stops.
    let clamp = |v: f32| f64::from(v.clamp(1.0e-8, 1.0 - 1.0e-8));
    let zero = Complex::new(0.0, 0.0);
    let mut a = [[zero; N + 1]; N];
    let mut add = |p1: i8, q1: i8, y: Complex| {
        if p1 >= 0 {
            a[p1 as usize][p1 as usize] = a[p1 as usize][p1 as usize] + y;
        }
        if q1 >= 0 {
            a[q1 as usize][q1 as usize] = a[q1 as usize][q1 as usize] + y;
        }
        if p1 >= 0 && q1 >= 0 {
            a[p1 as usize][q1 as usize] = a[p1 as usize][q1 as usize] - y;
            a[q1 as usize][p1 as usize] = a[q1 as usize][p1 as usize] - y;
        }
        if p1 == ToneStackDesign::IN && q1 >= 0 {
            a[q1 as usize][N] = a[q1 as usize][N] + y;
        }
        if q1 == ToneStackDesign::IN && p1 >= 0 {
            a[p1 as usize][N] = a[p1 as usize][N] + y;
        }
    };
    for r in p.resistors {
        let value = match r.knob {
            Knob::None => r.value,
            k => {
                let pos = match k {
                    Knob::Treble => t,
                    Knob::Mid => m,
                    _ => l,
                };
                r.value * clamp(if r.inverted { 1.0 - pos } else { pos })
            }
        };
        add(r.a, r.b, Complex::new(1.0 / value.max(1.0e-9), 0.0));
    }
    for c in p.caps {
        add(c.a, c.b, s.scale(c.value));
    }
    let n = p.num_nodes;
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        a.swap(col, pivot);
        let diag = a[col][col];
        for c in 0..=N {
            a[col][c] = a[col][c] / diag;
        }
        for r in 0..n {
            if r != col {
                let f = a[r][col];
                for c in 0..=N {
                    a[r][c] = a[r][c] - f * a[col][c];
                }
            }
        }
    }
    a[p.out_node][N]
}

/// What the running filter does: a sine through it, the amplitude out.
fn measured_gain(ts: &mut ToneStack, hz: f64) -> f32 {
    let (settle, measure) = ((SR * 0.4) as usize, (SR * 0.2) as usize);
    let inc = std::f64::consts::TAU * hz / SR;
    let mut phase = 0.0f64;
    let mut sum_sq = 0.0f64;
    for i in 0..settle + measure {
        phase += inc;
        let y = ts.process(phase.sin() as f32);
        if i >= settle {
            sum_sq += f64::from(y) * f64::from(y);
        }
    }
    ((sum_sq / measure as f64).sqrt() * 2f64.sqrt()) as f32
}

fn to_db(v: f64) -> f32 {
    (20.0 * v.max(1.0e-12).log10()) as f32
}

/// The response at pot fractions: the design with linear tapers.
fn fraction_response(d: &ToneStackDesign, t: f32, m: f32, b: f32, hz: f64) -> Complex {
    tone_stack::response(&d.with_linear_tapers(), t, m, b, hz)
}

/// The deepest point of the notch between 100 Hz and 2 kHz: (Hz, dB).
fn find_notch(p: &ToneStackDesign, t: f32, m: f32, l: f32) -> (f64, f32) {
    let mut best = (0.0, f32::MAX);
    for i in 0..=300 {
        let hz = 100.0 * 20f64.powf(f64::from(i) / 300.0);
        let db = to_db(tone_stack::response(p, t, m, l, hz).abs());
        if db < best.1 {
            best = (hz, db);
        }
    }
    best
}

#[test]
fn the_derived_state_space_matches_an_independent_nodal_solve() {
    let modern = tone_stacks::by_index(0);
    let mut worst = (0.0f32, 0.0f64);
    for t in [0.0f32, 0.3, 0.7, 1.0] {
        for m in [0.0f32, 0.5, 1.0] {
            for l in [0.0f32, 0.5, 1.0] {
                for i in 0..=40 {
                    let hz = 20.0 * 1000f64.powf(f64::from(i) / 40.0);
                    let derived = fraction_response(modern, t, m, l, hz);
                    let nodal = nodal_response(modern, t, m, l, hz);
                    let diff = (to_db(derived.abs()) - to_db(nodal.abs())).abs();
                    if diff > worst.0 {
                        worst = (diff, hz);
                    }
                }
            }
        }
    }
    println!(
        "derived against nodal: worst {:.5} dB at {:.0} Hz",
        worst.0, worst.1
    );
    assert!(worst.0 < 0.01);
}

#[test]
fn the_running_filter_measures_what_the_circuit_says() {
    let modern = tone_stacks::by_index(0);
    let mut ts = ToneStack::default();
    ts.prepare(SR);
    ts.set(modern, 0.6, 0.4, 0.7);
    let mut worst = (0.0f32, 0.0f64);
    for hz in [40.0, 80.0, 160.0, 320.0, 640.0, 1280.0, 2560.0, 5120.0] {
        let measured = to_db(f64::from(measured_gain(&mut ts, hz)));
        let wanted = to_db(tone_stack::response(modern, 0.6, 0.4, 0.7, hz).abs());
        println!("  {hz} Hz: measured {measured:.3} dB, the circuit {wanted:.3} dB");
        let diff = (measured - wanted).abs();
        if diff > worst.0 {
            worst = (diff, hz);
        }
    }
    println!("worst {:.3} dB at {:.0} Hz", worst.0, worst.1);
    assert!(worst.0 < 0.35);
}

#[test]
fn the_mid_scoop_is_where_the_circuit_puts_it() {
    let modern = tone_stacks::by_index(0);
    let (at, depth) = find_notch(modern, 1.0, 1.0, 1.0);
    println!("everything open: the notch at {at:.0} Hz, {depth:.1} dB");
    assert!(at > 300.0 && at < 550.0);
    let (_, noon) = find_notch(modern, 0.5, 0.5, 0.5);
    let (_, cut) = find_notch(modern, 0.5, 0.0, 0.5);
    println!("cutting the middle deepens the scoop: {noon:.1} dB to {cut:.1} dB");
    assert!(cut < noon - 4.0);
}

#[test]
fn the_american_set_is_more_scooped_than_the_british_one() {
    let (_, british) = find_notch(tone_stacks::by_index(0), 0.5, 0.5, 0.5);
    let (_, american) = find_notch(tone_stacks::by_index(2), 0.5, 0.5, 0.5);
    println!("'59 Bassman {american:.1} dB against the Marshall's {british:.1} dB");
    assert!(american < british - 2.0);
}

#[test]
fn the_controls_are_not_orthogonal() {
    let modern = tone_stacks::by_index(0);
    let at =
        |t: f32, m: f32, b: f32, hz: f64| to_db(tone_stack::response(modern, t, m, b, hz).abs());
    // Bass open, treble shut: the middle acts as a second treble control.
    let (cut, up) = (at(0.0, 0.0, 1.0, 5000.0), at(0.0, 1.0, 1.0, 5000.0));
    println!(
        "MIDDLE moves 5 kHz by {:.1} dB ({cut:.2} to {up:.2})",
        up - cut
    );
    assert!(up - cut > 10.0);
    // And the bass control moves 1 kHz: it changes the whole network's insertion loss.
    let (bass_cut, bass_up) = (at(0.5, 0.5, 0.0, 1000.0), at(0.5, 0.5, 1.0, 1000.0));
    println!("the bass control moves 1 kHz: {bass_cut:.2} dB against {bass_up:.2} dB");
    assert!((bass_up - bass_cut).abs() > 0.5);
}

/// A TSC-in-the-Web row: treble, middle and bass (0..10), and the response in dB at `REF_HZ`.
type Row = (f32, f32, f32, [f32; 9]);
const REF_HZ: [f64; 9] = [
    50.0, 100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0, 12800.0,
];

#[rustfmt::skip]
const MODERN_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-16.7230, -13.1626, -11.6804, -11.9024, -13.7770, -17.2699, -22.0227, -27.5862, -33.4773]),
    (2.5, 2.5, 2.5, [-4.0145, -3.5930, -5.1262, -8.7144, -12.3128, -11.8082, -10.2350, -9.5902, -9.4058]),
    (5.0, 5.0, 5.0, [-3.5924, -3.8821, -5.9798, -9.3612, -10.2944, -7.7939, -5.8901, -5.1789, -4.9775]),
    (7.5, 7.5, 7.5, [-3.9044, -4.5450, -6.8177, -9.4001, -8.6976, -5.6419, -3.5022, -2.6734, -2.4339]),
    (10.0, 10.0, 10.0, [-4.3803, -5.2435, -7.4870, -9.2287, -7.6537, -4.2259, -1.7089, -0.6562, -0.3404]),
    (5.0, 0.0, 5.0, [-3.6394, -3.6851, -5.5002, -10.2851, -17.6656, -12.4669, -8.8603, -7.7088, -7.3954]),
    (0.0, 5.0, 10.0, [-1.6830, -2.1029, -4.0898, -7.1232, -9.4597, -10.4344, -10.6969, -10.7569, -10.7711]),
    (10.0, 5.0, 0.0, [-15.6252, -12.4835, -10.9909, -9.9143, -7.8633, -4.5775, -1.9241, -0.7672, -0.4155]),
    (2.0, 8.0, 6.0, [-2.5935, -2.9844, -4.9117, -7.2865, -8.2197, -7.6230, -6.8933, -6.5841, -6.4937]),
];
#[rustfmt::skip]
const AMERICAN_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-18.3738, -15.7962, -15.0064, -15.4999, -17.5042, -20.9953, -25.3423, -30.5011, -36.2283]),
    (2.5, 2.5, 2.5, [-4.2786, -4.4283, -6.7510, -11.1747, -15.8465, -15.3071, -12.2321, -10.6797, -10.1843]),
    (5.0, 5.0, 5.0, [-3.3859, -4.2802, -7.2230, -11.5464, -13.5417, -10.5141, -7.2910, -5.7492, -5.2534]),
    (7.5, 7.5, 7.5, [-3.4132, -4.6675, -7.7816, -11.3605, -11.4873, -7.9463, -4.6482, -3.0155, -2.4772]),
    (10.0, 10.0, 10.0, [-3.6706, -5.1470, -8.2202, -10.9392, -10.0505, -6.3160, -2.8438, -1.0238, -0.4003]),
    (5.0, 0.0, 5.0, [-3.4097, -4.0771, -6.9082, -12.7558, -22.8610, -15.1070, -9.7390, -7.6606, -7.0217]),
    (0.0, 5.0, 10.0, [-1.8360, -2.9701, -5.8786, -9.6811, -12.5115, -13.6450, -13.7852, -13.7056, -13.6626]),
    (10.0, 5.0, 0.0, [-16.5314, -14.2112, -13.2260, -12.3850, -10.4363, -6.7583, -3.1094, -1.1393, -0.4569]),
    (2.0, 8.0, 6.0, [-2.6290, -3.6602, -6.3873, -9.5006, -10.9820, -10.3482, -8.9113, -8.0524, -7.7595]),
];
#[rustfmt::skip]
const AMERICAN_CUT_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-240.0000, -240.0000, -240.0000, -240.0000, -240.0000, -240.0000, -240.0000, -240.0000, -240.0000]),
    (2.5, 2.5, 2.5, [-13.5949, -15.6764, -20.1130, -26.8744, -27.0923, -20.8400, -17.2455, -15.8119, -15.3814]),
    (5.0, 5.0, 5.0, [-11.2349, -14.8251, -20.6982, -26.3444, -20.8096, -15.0380, -11.6020, -10.1662, -9.7267]),
    (7.5, 7.5, 7.5, [-10.7415, -15.0670, -21.3396, -23.8524, -17.3966, -11.8649, -8.3587, -6.8233, -6.3421]),
    (10.0, 10.0, 10.0, [-10.7696, -15.4931, -21.6354, -21.6096, -15.1845, -9.7078, -6.0169, -4.3052, -3.7503]),
    (5.0, 0.0, 5.0, [-11.5052, -15.1743, -21.7551, -34.6348, -22.8841, -16.0565, -12.4135, -10.9202, -10.4647]),
    (0.0, 5.0, 10.0, [-8.7881, -12.9920, -18.1442, -22.9684, -26.2079, -27.4134, -27.4598, -27.3187, -27.2568]),
    (10.0, 5.0, 0.0, [-29.8726, -28.3725, -25.1018, -20.2283, -14.7824, -9.7411, -6.1612, -4.4732, -3.9233]),
    (2.0, 8.0, 6.0, [-10.0282, -13.6460, -18.5728, -22.9133, -22.9218, -19.4006, -16.5715, -15.3414, -14.9646]),
];
#[rustfmt::skip]
const BAXANDALL_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-34.6785, -29.6366, -25.2492, -22.8906, -23.1756, -26.1673, -31.2604, -37.1885, -43.2303]),
    (2.5, 0.0, 2.5, [-16.7242, -18.6127, -21.1680, -21.5965, -19.4064, -17.4593, -17.0193, -17.3095, -17.5255]),
    (5.0, 0.0, 5.0, [-12.2280, -15.2113, -19.2925, -20.8319, -17.3042, -14.0359, -12.8758, -12.9010, -13.0507]),
    (7.5, 0.0, 7.5, [-8.6131, -11.3883, -15.4602, -19.9199, -17.1331, -12.2440, -9.8517, -9.3123, -9.3128]),
    (10.0, 0.0, 10.0, [-4.5612, -6.1369, -8.3371, -12.2097, -18.2864, -13.5084, -8.0194, -5.4494, -4.5730]),
    (0.0, 0.0, 10.0, [-3.9294, -5.2541, -8.6588, -14.7481, -21.8999, -26.8336, -31.7346, -37.3660, -43.2809]),
    (10.0, 0.0, 0.0, [-35.2967, -30.6490, -25.5121, -19.9312, -14.3764, -9.5804, -6.4191, -4.9478, -4.4394]),
    (2.0, 0.0, 8.0, [-7.4506, -10.1720, -15.2490, -21.2560, -21.6482, -19.4175, -18.6083, -18.6979, -18.8902]),
    (8.0, 0.0, 2.0, [-18.5304, -19.9868, -20.7591, -19.0072, -15.0431, -11.1583, -9.0736, -8.5567, -8.5046]),
];
#[rustfmt::skip]
const STUDIO_REF: &[Row] = &[
    (0.0, 1.0, 1.0, [-20.1528, -20.9317, -23.3083, -26.4074, -26.4288, -24.4053, -22.1332, -20.8585, -20.8169]),
    (2.5, 2.5, 2.5, [-17.0785, -19.6181, -24.7510, -29.1899, -25.7478, -21.4354, -18.0493, -16.4914, -16.2938]),
    (5.0, 5.0, 5.0, [-16.4914, -20.5576, -27.3874, -28.9858, -23.8626, -19.6825, -16.2128, -14.1744, -13.3578]),
    (7.5, 7.5, 7.5, [-17.1077, -22.0256, -29.6102, -27.9766, -23.0927, -19.1104, -15.0808, -12.0878, -10.6972]),
    (10.0, 10.0, 10.0, [-17.9611, -23.4696, -31.1096, -27.2469, -22.8947, -18.9421, -14.0455, -10.0186, -7.9988]),
    (5.0, 1.0, 5.0, [-15.6865, -19.3201, -25.2257, -33.6639, -29.0368, -21.5570, -16.6575, -14.0537, -13.1615]),
    (0.0, 5.0, 10.0, [-13.1852, -17.6715, -24.5061, -25.4484, -21.6416, -19.5701, -18.6113, -19.3142, -20.9033]),
    (10.0, 5.0, 1.0, [-25.3271, -26.4221, -29.3877, -29.7643, -24.3711, -18.7302, -13.6373, -9.8841, -7.9725]),
    (2.0, 8.0, 6.0, [-15.5137, -19.9679, -26.5854, -24.4507, -20.8008, -18.8695, -17.6927, -17.3240, -17.3151]),
];
#[rustfmt::skip]
const BOUTIQUE_REF: &[Row] = &[
    (0.0, 1.0, 1.0, [-31.1841, -37.5880, -33.0383, -29.0622, -28.1150, -29.3541, -32.8116, -37.8907, -43.6423]),
    (2.5, 2.5, 2.5, [-23.6787, -28.6831, -30.2105, -28.0030, -24.7303, -21.2241, -18.9573, -18.0665, -17.8066]),
    (5.0, 5.0, 5.0, [-17.7669, -20.9787, -23.2188, -22.9927, -19.9205, -15.9829, -13.2244, -12.0531, -11.6973]),
    (7.5, 7.5, 7.5, [-13.8726, -16.1199, -17.8403, -18.1039, -16.3430, -12.9939, -9.8634, -8.2220, -7.6651]),
    (10.0, 10.0, 10.0, [-10.7348, -12.2711, -13.3954, -13.7202, -13.1177, -11.1456, -8.0227, -5.4176, -4.2067]),
    (5.0, 1.0, 5.0, [-17.7784, -24.5330, -31.8062, -27.9369, -22.2576, -17.5115, -14.5360, -13.3085, -12.9384]),
    (0.0, 5.0, 10.0, [-11.4039, -13.7889, -15.7735, -18.3913, -21.4061, -24.4409, -28.5034, -33.7566, -39.5543]),
    (10.0, 5.0, 1.0, [-31.0696, -32.9412, -30.6164, -25.7674, -20.1557, -14.5885, -9.8264, -6.8048, -5.5457]),
    (2.0, 8.0, 6.0, [-15.3411, -17.2320, -19.5408, -21.7640, -21.7996, -19.7990, -18.0510, -17.3171, -17.0998]),
];
#[rustfmt::skip]
const BAXANDALL_HI_FI_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-15.2784, -12.6942, -9.6606, -7.7353, -6.9144, -6.6573, -7.1321, -9.0621, -12.9810]),
    (2.5, 0.0, 2.5, [-10.2730, -9.6774, -8.5623, -7.5681, -7.0955, -7.1654, -8.1507, -9.8387, -11.0573]),
    (5.0, 0.0, 5.0, [-6.9111, -6.9972, -7.1967, -7.4089, -7.4699, -7.4660, -7.5493, -7.6614, -7.7161]),
    (7.5, 0.0, 7.5, [-4.3965, -4.7483, -5.6729, -6.9862, -7.7951, -7.6678, -6.6336, -5.6419, -5.2122]),
    (10.0, 0.0, 10.0, [-2.3489, -2.8090, -4.0698, -6.0688, -7.6633, -8.0934, -6.7096, -4.3209, -2.7385]),
    (0.0, 0.0, 10.0, [-2.3444, -2.7912, -3.9969, -5.7715, -6.7402, -6.7889, -7.2101, -9.0956, -12.9927]),
    (10.0, 0.0, 0.0, [-15.2940, -12.7317, -9.7490, -7.9869, -7.5731, -7.5149, -6.3418, -4.1961, -2.7062]),
    (2.0, 0.0, 8.0, [-3.9536, -4.3236, -5.2902, -6.5833, -7.1296, -7.2307, -8.1804, -10.1820, -11.9062]),
    (8.0, 0.0, 2.0, [-11.1161, -10.2972, -8.8905, -7.8305, -7.5775, -7.3955, -6.3697, -5.2471, -4.7339]),
];
#[rustfmt::skip]
const ONE_KNOB_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-6.2581, -6.9256, -9.2513, -15.6592, -11.7554, -4.8634, -1.6696, -0.5314, -0.2074]),
    (0.0, 1.0, 0.0, [-5.8297, -6.5276, -8.7679, -13.3305, -10.8201, -5.1988, -2.2909, -1.2439, -0.9460]),
    (0.0, 2.0, 0.0, [-5.3710, -6.0774, -8.1452, -11.3879, -9.7358, -5.2961, -2.7038, -1.7497, -1.4774]),
    (0.0, 3.0, 0.0, [-4.8786, -5.5715, -7.4120, -9.7261, -8.6166, -5.1901, -2.9359, -2.0803, -1.8346]),
    (0.0, 4.0, 0.0, [-4.3484, -5.0064, -6.5908, -8.2461, -7.4957, -4.9085, -3.0048, -2.2549, -2.0375]),
    (0.0, 5.0, 0.0, [-3.7755, -4.3777, -5.6952, -6.8748, -6.3727, -4.4708, -2.9204, -2.2836, -2.0968]),
    (0.0, 6.0, 0.0, [-3.1540, -3.6802, -4.7306, -5.5586, -5.2337, -3.8890, -2.6860, -2.1694, -2.0157]),
    (0.0, 8.0, 0.0, [-1.7353, -2.0471, -2.5762, -2.9235, -2.8220, -2.2993, -1.7500, -1.4910, -1.4112]),
    (0.0, 10.0, 0.0, [-0.0098, -0.0120, -0.0158, -0.0208, -0.0309, -0.0528, -0.0771, -0.0896, -0.0936]),
];
#[rustfmt::skip]
const PARALLEL_REF: &[Row] = &[
    (0.0, 1.0, 1.0, [-32.0392, -36.6380, -40.7560, -43.2212, -44.4398, -45.7886, -48.6019, -53.1979, -58.7720]),
    (2.5, 2.5, 2.5, [-24.2257, -29.3332, -34.6638, -35.6188, -28.5931, -21.0208, -16.4059, -14.5874, -14.0497]),
    (5.0, 5.0, 5.0, [-18.0598, -23.0547, -28.1072, -29.2178, -22.8937, -15.5695, -10.9249, -8.9903, -8.3977]),
    (7.5, 7.5, 7.5, [-14.1948, -19.1392, -24.2156, -25.9801, -20.2993, -12.9822, -7.9015, -5.4740, -4.6551]),
    (10.0, 10.0, 10.0, [-11.1675, -16.1115, -21.4594, -24.4622, -19.5820, -12.0949, -6.2222, -2.6579, -1.1486]),
    (5.0, 1.0, 5.0, [-19.4353, -25.3918, -35.6328, -34.1058, -22.9805, -15.5566, -11.0351, -9.1443, -8.5635]),
    (0.0, 5.0, 10.0, [-12.5985, -17.4590, -22.6986, -27.1505, -29.9992, -31.9804, -34.8616, -39.4004, -44.9438]),
    (10.0, 5.0, 1.0, [-26.6025, -28.9081, -28.6146, -24.8401, -18.3553, -11.3599, -5.8005, -2.4575, -1.0786]),
    (2.0, 8.0, 6.0, [-16.0441, -20.3307, -23.8920, -25.9500, -26.4744, -22.3391, -17.7999, -15.9230, -15.3697]),
];
#[rustfmt::skip]
const TILT_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-6.0205, -7.5506, -10.9349, -15.8628, -21.2925, -26.5498, -31.7749, -37.3857, -43.2743]),
    (2.5, 2.5, 0.0, [-8.8957, -10.6134, -12.0862, -12.9710, -14.0712, -15.8223, -16.8303, -16.8805, -16.8288]),
    (5.0, 5.0, 0.0, [-10.5190, -11.0151, -11.3974, -12.0815, -13.8196, -15.6066, -14.3929, -13.1595, -12.7345]),
    (7.5, 7.5, 0.0, [-11.6498, -11.0296, -10.8744, -11.4339, -13.2095, -14.8669, -12.9651, -11.1321, -10.4649]),
    (10.0, 10.0, 0.0, [-13.1195, -11.1018, -10.0537, -9.9629, -10.6420, -11.7856, -12.6086, -13.0800, -13.8259]),
    (0.0, 10.0, 0.0, [-6.5878, -6.8536, -7.0860, -7.6882, -9.3575, -12.5421, -16.9858, -22.3562, -28.1793]),
    (10.0, 0.0, 0.0, [-13.9773, -16.0662, -22.1806, -26.1509, -15.7397, -9.3669, -5.1607, -3.0856, -2.3778]),
    (2.0, 8.0, 0.0, [-8.4553, -8.6282, -8.7005, -9.2656, -11.0578, -14.4134, -18.0239, -20.2576, -21.1090]),
    (8.0, 2.0, 0.0, [-12.5262, -14.3077, -16.2450, -16.9804, -15.9715, -12.5826, -9.0307, -7.2618, -6.6859]),
];
#[rustfmt::skip]
const BRIDGED_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-37.1847, -34.2838, -33.3381, -33.9578, -36.4536, -40.8985, -46.4200, -52.3066, -58.2930]),
    (2.5, 0.0, 2.5, [-7.6964, -9.2777, -9.8619, -9.5906, -8.8130, -8.1975, -7.9539, -7.8839, -7.8657]),
    (5.0, 0.0, 5.0, [-5.8669, -6.5355, -6.7321, -6.4839, -5.7820, -5.0499, -4.6967, -4.5867, -4.5575]),
    (7.5, 0.0, 7.5, [-4.6847, -5.3768, -6.0453, -6.1387, -5.4536, -4.2821, -3.4754, -3.1754, -3.0909]),
    (10.0, 0.0, 10.0, [-3.6500, -3.9248, -4.9702, -8.2461, -16.5046, -11.2640, -4.5715, -1.6225, -0.6067]),
    (0.0, 0.0, 10.0, [-4.8771, -8.7278, -14.3735, -21.4967, -30.0385, -38.5157, -45.7274, -52.1256, -58.2473]),
    (10.0, 0.0, 0.0, [-36.9858, -31.0861, -25.1085, -19.1382, -13.2838, -7.8642, -3.6522, -1.3651, -0.5385]),
    (2.0, 0.0, 8.0, [-6.1838, -8.8004, -10.5625, -10.8707, -10.1770, -9.5549, -9.3098, -9.2397, -9.2215]),
    (8.0, 0.0, 2.0, [-6.7304, -6.7938, -6.7515, -6.4734, -5.6577, -4.3319, -3.3434, -2.9540, -2.8419]),
];
#[rustfmt::skip]
const SINGLE_TONE_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-45.9264, -38.2482, -31.6948, -25.5447, -19.5493, -13.7599, -8.5847, -4.8916, -3.1194]),
    (1.0, 0.0, 0.0, [-17.7503, -16.8257, -17.3598, -20.2047, -23.7417, -15.6983, -9.2509, -5.1531, -3.2223]),
    (2.0, 0.0, 0.0, [-13.5724, -13.1613, -14.4612, -18.9113, -26.1723, -16.1869, -9.4788, -5.2880, -3.2945]),
    (3.0, 0.0, 0.0, [-11.6400, -11.5622, -13.3080, -18.3716, -27.4761, -16.6148, -9.7444, -5.4570, -3.3868]),
    (4.0, 0.0, 0.0, [-10.5004, -10.6445, -12.6626, -17.9902, -28.3162, -17.1219, -10.0843, -5.6792, -3.5099]),
    (5.0, 0.0, 0.0, [-9.7251, -10.0215, -12.2104, -17.6307, -28.7946, -17.7876, -10.5424, -5.9854, -3.6822]),
    (6.0, 0.0, 0.0, [-9.1346, -9.5374, -11.8313, -17.2338, -28.7657, -18.7314, -11.1969, -6.4345, -3.9402]),
    (8.0, 0.0, 0.0, [-8.1524, -8.6751, -11.0366, -16.1158, -26.0599, -22.8564, -14.0132, -8.4867, -5.2033]),
    (10.0, 0.0, 0.0, [-6.9047, -7.4325, -9.6391, -13.8049, -19.0976, -24.4886, -28.9943, -31.7335, -33.0783]),
];
#[rustfmt::skip]
const TWO_KNOB_REF: &[Row] = &[
    (0.0, 0.0, 0.0, [-22.6333, -21.5250, -21.1953, -21.1011, -21.0476, -20.9388, -20.7171, -20.4952, -20.3903]),
    (2.5, 0.0, 2.5, [-8.9539, -10.0850, -13.4715, -18.3411, -21.9409, -19.8045, -15.8579, -13.4976, -12.6208]),
    (5.0, 0.0, 5.0, [-9.3943, -11.4618, -15.8189, -21.6571, -23.6077, -18.0669, -13.0307, -10.0216, -8.8128]),
    (7.5, 0.0, 7.5, [-10.5008, -13.0091, -17.8828, -24.4836, -23.6207, -16.7058, -11.1088, -7.2913, -5.4771]),
    (10.0, 0.0, 10.0, [-11.5261, -14.1366, -19.6221, -31.8651, -25.2374, -16.1021, -9.8029, -4.8808, -1.8420]),
    (0.0, 0.0, 10.0, [-3.9039, -5.8031, -9.8245, -15.1553, -20.9179, -26.6547, -32.1767, -37.7255, -43.5300]),
    (10.0, 0.0, 0.0, [-30.0853, -28.7049, -27.4277, -24.8264, -20.4182, -15.0096, -9.5100, -4.7884, -1.8084]),
    (2.0, 0.0, 8.0, [-6.3325, -8.5317, -12.7769, -17.9812, -21.8243, -20.3681, -16.7397, -14.5077, -13.6814]),
    (8.0, 0.0, 2.0, [-13.5966, -14.6610, -18.2820, -24.0429, -23.1851, -16.4402, -10.7771, -6.7723, -4.7806]),
];

/// Each stack against its reference at pot fractions (the tapers are tested apart): the worst
/// difference and where.
fn against(design: &ToneStackDesign, rows: &[Row]) -> f32 {
    let mut worst = (0.0f32, String::new());
    for (t, m, l, dbs) in rows {
        for (k, want) in dbs.iter().enumerate() {
            // A rheostat middle at zero grounds the network: the reference is exactly silent, ours
            // limited by the clamp that keeps the solve conditioned. Two kinds of silence.
            if *want < -120.0 {
                continue;
            }
            let ours = to_db(fraction_response(design, t * 0.1, m * 0.1, l * 0.1, REF_HZ[k]).abs());
            let diff = (ours - want).abs();
            if diff > worst.0 {
                worst = (
                    diff,
                    format!(
                        "{} Hz at t={t} m={m} l={l} ({ours:.3} against {want:.3})",
                        REF_HZ[k]
                    ),
                );
            }
        }
    }
    println!(
        "the {} stack against its reference: {:.4} dB across {} points, worst at {}",
        design.name,
        worst.0,
        rows.len() * 9,
        worst.1
    );
    worst.0
}

#[test]
fn every_stack_matches_an_independent_implementation_of_its_circuit() {
    let cases: [(usize, &[Row]); 13] = [
        (0, MODERN_REF),
        (2, AMERICAN_REF),
        (3, AMERICAN_CUT_REF),
        (4, TWO_KNOB_REF),
        (5, BAXANDALL_REF),
        (6, STUDIO_REF),
        (7, BOUTIQUE_REF),
        (8, BAXANDALL_HI_FI_REF),
        (9, ONE_KNOB_REF),
        (10, PARALLEL_REF),
        (11, TILT_REF),
        (12, BRIDGED_REF),
        (13, SINGLE_TONE_REF),
    ];
    let worst = cases
        .iter()
        .map(|(i, rows)| against(tone_stacks::by_index(*i as i32), rows))
        .fold(0.0f32, f32::max);
    assert!(worst < 0.02, "{worst} dB");

    // The rheostat middle's defining behaviour: all three at zero ground the network; a pot
    // middle does not.
    let at_zero =
        |i| to_db(fraction_response(tone_stacks::by_index(i), 0.0, 0.0, 0.0, 1000.0).abs());
    let (cut, pot) = (at_zero(3), at_zero(0));
    println!("everything at zero: rheostat middle {cut:.1} dB, potentiometer middle {pot:.1} dB");
    assert!(cut < -60.0 && pot > -30.0);
    // And the one not checked, said out loud.
    println!(
        "'{}' has no published reference: the Modern network with the two values the sources agree changed",
        tone_stacks::by_index(1).name
    );
    assert_eq!(tone_stacks::by_index(1).name, "Classic");
}

#[test]
fn the_documented_extremes_and_the_tapers() {
    let modern = tone_stacks::by_index(0);
    let american = tone_stacks::by_index(2);
    let at =
        |t: f32, m: f32, b: f32, hz: f64| to_db(tone_stack::response(modern, t, m, b, hz).abs());
    // A potentiometer middle keeps a path to ground: all three at zero loses most, not all.
    let (dead, open) = (at(0.0, 0.0, 0.0, 1000.0), at(1.0, 1.0, 1.0, 1000.0));
    println!("all at zero {dead:.1} dB against {open:.1} dB wide open");
    assert!(dead < open - 5.0 && dead > -40.0);
    let dc = at(0.5, 0.5, 0.5, 0.1);
    println!("no DC path: {dc:.1} dB at 0.1 Hz");
    assert!(dc < -40.0);
    let top = at(1.0, 0.5, 0.5, 15_000.0);
    println!("treble wide open passes the top: {top:.2} dB");
    assert!(top > -1.0);

    // The Marshall's bass is a log B: noon is a tenth of the pot.
    let noon = modern.tapered(Knob::Bass, 0.5);
    println!("the Marshall bass at noon: {noon:.3} of the pot");
    assert!((noon - 0.1).abs() < 1e-6);
    let ends = (
        modern.tapered(Knob::Bass, 1.0),
        modern.tapered(Knob::Bass, 0.0),
    );
    println!("its ends: {ends:?}");
    assert!((ends.0 - 1.0).abs() < 1e-6 && ends.1.abs() < 1e-6);
    let bassman = american.tapered(Knob::Bass, 0.5);
    println!("the Bassman's log A at noon: {bassman:.3}");
    assert!(bassman > noon);

    let mid = at(0.5, 0.5, 0.5, 1000.0);
    println!("insertion loss at 1 kHz: {mid:.1} dB");
    assert!(mid < -5.0 && mid > -15.0);
}

#[test]
fn every_stack_says_which_controls_it_has() {
    // The editor greys what a stack does not have; read from the netlist.
    for d in tone_stacks::ALL {
        let uses = [Knob::Treble, Knob::Mid, Knob::Bass].map(|k| d.uses(k));
        println!(
            "{}: treble {}, middle {}, bass {}",
            d.name, uses[0], uses[1], uses[2]
        );
    }
    assert!(
        !tone_stacks::by_index(4).uses(Knob::Mid),
        "Two Knob has no middle"
    );
    assert!(
        !tone_stacks::by_index(9).uses(Knob::Treble),
        "One Knob has no treble"
    );
    assert_eq!(tone_stacks::NAMES.len(), tone_stacks::count());
    for (i, d) in tone_stacks::ALL.iter().enumerate() {
        assert_eq!(d.name, tone_stacks::NAMES[i]);
    }
}
