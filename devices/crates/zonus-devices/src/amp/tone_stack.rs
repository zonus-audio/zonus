//! A passive tone stack described as a netlist and solved from it (C++ `ToneStack.{h,cpp}`): the
//! network a valve amplifier puts between its preamp and its power amp. The controls share
//! components, so they are not orthogonal, and it only cuts.
//!
//! The state space is derived from the components at control rate: nodal analysis of the
//! resistive network with the capacitor currents as unknown injections, the node voltages
//! eliminated, which leaves `dx/dt = A x + B u`, `y = C x + D u` with one state per capacitor.
//! The running filter is its bilinear (trapezoidal) discretisation, in `f32`. A control enters as a
//! resistance, through its own taper (the Marshall's bass is a log B: noon is a tenth of the pot).
//!
//! Class A: the C++ arithmetic, `f64` where it solves and `f32` where it runs, the multiply-adds
//! clang fused (read off the reference's disassembly of `ToneStack::derive`, `ToneStack::set`, the
//! two eliminations and the amp's inlined `process`) written as `mul_add`.

use zonus_dsp::contract::{mul_add as fma, mul_add_f64 as fma64};

use crate::speaker_load::Complex;

pub const MAX_NODES: usize = 10;
pub const MAX_CAPS: usize = 6;
const MAX_STATES: usize = MAX_CAPS;
const RHS: usize = MAX_CAPS + 2;

/// Which control a resistor belongs to; `None` is a fixed component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    None,
    Treble,
    Mid,
    Bass,
}

/// How a control's rotation maps onto its resistance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taper {
    Linear,
    LogA,
    LogB,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resistor {
    pub a: i8,
    pub b: i8,
    /// The pot's total when `knob` is set, the resistance otherwise.
    pub value: f64,
    pub knob: Knob,
    /// The section above the wiper: `(1 - position) x value`.
    pub inverted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacitor {
    pub a: i8,
    pub b: i8,
    pub value: f64,
}

/// A stack's netlist: unknown nodes `0..num_nodes`, the driven input [`ToneStackDesign::IN`] and
/// ground [`ToneStackDesign::GND`].
#[derive(Clone, Copy, Debug)]
pub struct ToneStackDesign {
    pub name: &'static str,
    pub num_nodes: usize,
    pub out_node: usize,
    /// Kept as the C++ aggregate has it; [`ToneStackDesign::uses`] is what the editor reads.
    pub has_mid: bool,
    pub treble_taper: Taper,
    pub mid_taper: Taper,
    pub bass_taper: Taper,
    pub resistors: &'static [Resistor],
    pub caps: &'static [Capacitor],
}

impl ToneStackDesign {
    /// The driven node: a known voltage, not an unknown.
    pub const IN: i8 = -1;
    pub const GND: i8 = -2;

    /// Whether this circuit has control `k` at all, read from the netlist.
    pub fn uses(&self, k: Knob) -> bool {
        self.resistors.iter().any(|r| r.knob == k)
    }

    /// A 0..1 knob position through a control's own taper.
    pub fn tapered(&self, k: Knob, position: f32) -> f32 {
        let which = match k {
            Knob::Treble => self.treble_taper,
            Knob::Mid => self.mid_taper,
            _ => self.bass_taper,
        };
        let p = position * 10.0;
        let r = p.clamp(0.0, 10.0);
        match which {
            Taper::LogA => (if r < 5.0 { 0.6 * r } else { fma(r, 1.4, -4.0) }) * 0.1,
            Taper::LogB => (if r < 5.0 { 0.2 * r } else { fma(r, 1.8, -8.0) }) * 0.1,
            Taper::Linear => r * 0.1,
        }
    }

    /// The same design with every taper linear, so a position is the pot fraction itself.
    pub fn with_linear_tapers(&self) -> Self {
        Self {
            treble_taper: Taper::Linear,
            mid_taper: Taper::Linear,
            bass_taper: Taper::Linear,
            ..*self
        }
    }
}

/// The continuous-time state space a netlist produces.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateSpace {
    pub states: usize,
    pub a: [[f64; MAX_CAPS]; MAX_CAPS],
    pub b: [f64; MAX_CAPS],
    pub c: [f64; MAX_CAPS],
    pub d: f64,
}

/// A pot at a stop is a short or an open circuit, both infinities in a conductance matrix: held
/// to 1e-8 of the pot from either end.
fn section_r(r: &Resistor, t: f32, m: f32, b: f32) -> f64 {
    if r.knob == Knob::None {
        return r.value;
    }
    let pos = match r.knob {
        Knob::Treble => t,
        Knob::Mid => m,
        _ => b,
    };
    let v = if r.inverted { 1.0 - pos } else { pos };
    let (lo, hi) = (1.0e-8f32, 1.0f32 - 1.0e-8f32);
    let f = if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    };
    r.value * f64::from(f)
}

/// Gauss-Jordan with partial pivoting on `[G | rhs]`.
fn solve_nodes(
    g: &mut [[f64; MAX_NODES]; MAX_NODES],
    rhs: &mut [[f64; RHS]; MAX_NODES],
    n: usize,
    rhs_count: usize,
) {
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if g[r][col].abs() > g[pivot][col].abs() {
                pivot = r;
            }
        }
        if pivot != col {
            g.swap(col, pivot);
            rhs.swap(col, pivot);
        }
        let diag = if g[col][col] != 0.0 {
            g[col][col]
        } else {
            1.0e-30
        };
        for c in 0..n {
            g[col][c] /= diag;
        }
        for c in 0..rhs_count {
            rhs[col][c] /= diag;
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let f = g[r][col];
            if f == 0.0 {
                continue;
            }
            for c in 0..n {
                g[r][c] = fma64(-f, g[col][c], g[r][c]);
            }
            for c in 0..rhs_count {
                rhs[r][c] = fma64(-f, rhs[col][c], rhs[r][c]);
            }
        }
    }
}

/// The inverse of the top-left `n x n` of `a`, in place, by the same elimination.
fn invert_small(a: &mut [[f64; MAX_STATES]; MAX_STATES], n: usize) {
    let mut inv = [[0.0f64; MAX_STATES]; MAX_STATES];
    for (i, row) in inv.iter_mut().enumerate().take(n) {
        row[i] = 1.0;
    }
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        if pivot != col {
            a.swap(col, pivot);
            inv.swap(col, pivot);
        }
        let d = if a[col][col] != 0.0 {
            a[col][col]
        } else {
            1.0e-30
        };
        for c in 0..n {
            a[col][c] /= d;
            inv[col][c] /= d;
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let f = a[r][col];
            if f == 0.0 {
                continue;
            }
            for c in 0..n {
                a[r][c] = fma64(-f, a[col][c], a[r][c]);
                inv[r][c] = fma64(-f, inv[col][c], inv[r][c]);
            }
        }
    }
    *a = inv;
}

/// The state space of `d` with its controls at the pot fractions `t`, `m` and `b` (already through
/// the tapers, so a test can compare the circuit alone).
pub fn derive(d: &ToneStackDesign, t: f32, m: f32, b: f32) -> StateSpace {
    let n = d.num_nodes;
    let nc = d.caps.len();
    let (src, probe, rhs_count) = (nc, nc + 1, nc + 2);
    let mut g = [[0.0f64; MAX_NODES]; MAX_NODES];
    let mut rhs = [[0.0f64; RHS]; MAX_NODES];

    for r in d.resistors {
        let gg = 1.0 / section_r(r, t, m, b).max(1.0e-9);
        let (a, bb) = (r.a, r.b);
        if a >= 0 {
            g[a as usize][a as usize] += gg;
        }
        if bb >= 0 {
            g[bb as usize][bb as usize] += gg;
        }
        if a >= 0 && bb >= 0 {
            g[a as usize][bb as usize] -= gg;
            g[bb as usize][a as usize] -= gg;
        }
        // A resistor to the known input becomes a current source into its other node.
        if a == ToneStackDesign::IN && bb >= 0 {
            rhs[bb as usize][src] += gg;
        }
        if bb == ToneStackDesign::IN && a >= 0 {
            rhs[a as usize][src] += gg;
        }
    }

    let mut m_mat = [[0.0f64; MAX_NODES]; MAX_CAPS];
    let mut mu = [0.0f64; MAX_CAPS];
    for (k, c) in d.caps.iter().enumerate() {
        if c.a >= 0 {
            rhs[c.a as usize][k] -= 1.0;
            m_mat[k][c.a as usize] += 1.0;
        }
        if c.b >= 0 {
            rhs[c.b as usize][k] += 1.0;
            m_mat[k][c.b as usize] -= 1.0;
        }
        if c.a == ToneStackDesign::IN {
            mu[k] += 1.0;
        }
        if c.b == ToneStackDesign::IN {
            mu[k] -= 1.0;
        }
    }
    rhs[d.out_node][probe] = 1.0;

    // rhs now holds G^-1 applied to each column.
    solve_nodes(&mut g, &mut rhs, n, rhs_count);

    // K = M G^-1 N, d = M G^-1 b_u + mu.
    let mut k = [[0.0f64; MAX_STATES]; MAX_STATES];
    let mut dv = [0.0f64; MAX_STATES];
    for i in 0..nc {
        for j in 0..nc {
            let mut sum = 0.0;
            for node in 0..n {
                sum = fma64(m_mat[i][node], rhs[node][j], sum);
            }
            k[i][j] = sum;
        }
        let mut sum = 0.0;
        for node in 0..n {
            sum = fma64(m_mat[i][node], rhs[node][src], sum);
        }
        dv[i] = sum + mu[i];
    }

    let mut k_inv = k;
    invert_small(&mut k_inv, nc);

    let mut ss = StateSpace {
        states: nc,
        ..StateSpace::default()
    };
    for i in 0..nc {
        let cap = d.caps[i].value.max(1.0e-18);
        for j in 0..nc {
            ss.a[i][j] = k_inv[i][j] / cap;
        }
        let mut sum = 0.0;
        for j in 0..nc {
            sum = fma64(k_inv[i][j], dv[j], sum);
        }
        ss.b[i] = -sum / cap;
    }

    // The output row: G is symmetric, so a unit probe at the output gives G^-1's output row.
    let mut z_n = [0.0f64; MAX_CAPS];
    for (j, c) in d.caps.iter().enumerate() {
        let mut sum = 0.0;
        if c.a >= 0 {
            sum -= rhs[c.a as usize][probe];
        }
        if c.b >= 0 {
            sum += rhs[c.b as usize][probe];
        }
        z_n[j] = sum;
    }
    for j in 0..nc {
        let mut sum = 0.0;
        for i in 0..nc {
            sum = fma64(z_n[i], k_inv[i][j], sum);
        }
        ss.c[j] = sum;
    }
    ss.d = rhs[d.out_node][src];
    for j in 0..nc {
        ss.d = fma64(-ss.c[j], dv[j], ss.d);
    }
    ss
}

/// The state space of `d` at knob positions (0..1), through the tapers.
fn derive_at(d: &ToneStackDesign, treble: f32, mid: f32, bass: f32) -> StateSpace {
    derive(
        d,
        d.tapered(Knob::Treble, treble),
        d.tapered(Knob::Mid, mid),
        d.tapered(Knob::Bass, bass),
    )
}

/// The same circuit's continuous-time response at `hz`, knob positions 0..1 through the tapers:
/// what the editor draws, from the netlist the audio runs through.
pub fn response(d: &ToneStackDesign, treble: f32, mid: f32, bass: f32, hz: f64) -> Complex {
    let ss = derive_at(d, treble, mid, bass);
    let s = Complex::new(0.0, std::f64::consts::TAU * hz);
    let n = ss.states;
    let zero = Complex::new(0.0, 0.0);
    // (sI - A) v = B, then C v + D.
    let mut a = [[zero; MAX_CAPS + 1]; MAX_CAPS];
    for i in 0..n {
        for j in 0..n {
            let diag = if i == j { s } else { zero };
            a[i][j] = diag - Complex::new(ss.a[i][j], 0.0);
        }
        a[i][n] = Complex::new(ss.b[i], 0.0);
    }
    for col in 0..n {
        let mut pivot = col;
        for r in col + 1..n {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        a.swap(col, pivot);
        let diag = if a[col][col].abs() > 0.0 {
            a[col][col]
        } else {
            Complex::new(1.0e-30, 0.0)
        };
        for c in 0..=n {
            a[col][c] = a[col][c] / diag;
        }
        for r in 0..n {
            if r == col {
                continue;
            }
            let f = a[r][col];
            for c in 0..=n {
                a[r][c] = a[r][c] - f * a[col][c];
            }
        }
    }
    let mut out = Complex::new(ss.d, 0.0);
    for i in 0..n {
        out = out + a[i][n].scale(ss.c[i]);
    }
    out
}

/// The running filter: the bilinear discretisation of the netlist's state space, in `f32`.
#[derive(Clone, Debug)]
pub struct ToneStack {
    sr: f64,
    states: usize,
    ad: [[f32; MAX_STATES]; MAX_STATES],
    bd: [f32; MAX_STATES],
    cd: [f32; MAX_STATES],
    dd: f32,
    state: [f32; MAX_STATES],
    prev_u: f32,
}

impl Default for ToneStack {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            states: 0,
            ad: [[0.0; MAX_STATES]; MAX_STATES],
            bd: [0.0; MAX_STATES],
            cd: [0.0; MAX_STATES],
            dd: 0.0,
            state: [0.0; MAX_STATES],
            prev_u: 0.0,
        }
    }
}

/// How many of `n` terms clang sums from a vector of products (each rounded, then added in order)
/// before the rest are fused one by one: the multiples of four once there are more than three.
fn unfused_terms(n: usize) -> usize {
    if n > 3 { n & !3 } else { 0 }
}

impl ToneStack {
    pub fn prepare(&mut self, sample_rate: f64) {
        self.sr = sample_rate.max(1000.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.state = [0.0; MAX_STATES];
        self.prev_u = 0.0;
    }

    /// Rebuilds the filter from the netlist at knob positions 0..1 (through the tapers). Control
    /// rate: a few small solves, fixed arrays, no allocation.
    pub fn set(&mut self, design: &ToneStackDesign, treble: f32, mid: f32, bass: f32) {
        let ss = derive_at(design, treble, mid, bass);
        let half = 0.5 / self.sr;
        let n = ss.states;
        self.states = n;

        // (I - (T/2) A) x[n] = (I + (T/2) A) x[n-1] + (T/2) B (u[n] + u[n-1])
        let mut lhs = [[0.0f64; MAX_STATES]; MAX_STATES];
        let mut rhs = [[0.0f64; MAX_STATES]; MAX_STATES];
        for i in 0..n {
            for j in 0..n {
                let eye = if i == j { 1.0 } else { 0.0 };
                lhs[i][j] = fma64(-half, ss.a[i][j], eye);
                rhs[i][j] = fma64(half, ss.a[i][j], eye);
            }
        }
        invert_small(&mut lhs, n);
        for i in 0..n {
            for j in 0..n {
                let mut sum = 0.0;
                for q in 0..n {
                    sum = fma64(lhs[i][q], rhs[q][j], sum);
                }
                self.ad[i][j] = sum as f32;
            }
            let mut sum = 0.0;
            for q in 0..n {
                sum = fma64(lhs[i][q], ss.b[q], sum);
            }
            self.bd[i] = (half * sum) as f32;
        }
        for j in 0..n {
            self.cd[j] = ss.c[j] as f32;
        }
        self.dd = ss.d as f32;
    }

    /// One sample: `x[n] = Ad x[n-1] + Bd (u[n] + u[n-1])`, `y = Cd x[n] + Dd u[n]`.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let u = x + self.prev_u;
        self.prev_u = x;
        let s = self.state;
        let n = self.states;
        let split = unfused_terms(n);
        for i in 0..n {
            let mut acc = self.bd[i] * u;
            for j in 0..n {
                if j < split {
                    acc += self.ad[i][j] * s[j];
                } else {
                    acc = fma(self.ad[i][j], s[j], acc);
                }
            }
            self.state[i] = acc;
        }
        let mut y = x * self.dd;
        for i in 0..n {
            if i < split {
                y += self.cd[i] * self.state[i];
            } else {
                y = fma(self.cd[i], self.state[i], y);
            }
        }
        y
    }
}
