//! The randomness of the stretch: `std::default_random_engine` and
//! `std::uniform_real_distribution<float>` as libc++ (the reference's standard library) defines them —
//! `minstd_rand` (multiplier 48271, modulus 2^31 - 1) and `generate_canonical<float, 24>`, which takes
//! one draw (`log2` of the range is 30 bits, more than float's 24).
//!
//! **Seeded deterministically, unlike the C++.** `SignalsmithStretch`'s default constructor seeds
//! from `std::random_device`, so the C++ itself differs from run to run wherever the randomness is
//! used — which is only on a block whose time factor exceeds 2 (`maxCleanStretch`). A pitch shifter
//! runs at a time factor of 1, and the one block that exceeds it is the first after a reset, whose
//! analysis sees only the cleared input history, so every value the randomness touches there is
//! zero. Seeded with `minstd_rand`'s own default (1) here, so two runs are the same.

/// libc++ `minstd_rand`.
#[derive(Clone)]
pub struct MinStdRand {
    x: u32,
}

const MODULUS: u64 = 2_147_483_647;
const MULTIPLIER: u64 = 48_271;

impl MinStdRand {
    pub const DEFAULT_SEED: u32 = 1;
    pub const MIN: u32 = 1;
    pub const MAX: u32 = (MODULUS - 1) as u32;

    pub fn new(seed: u32) -> Self {
        let x = (seed as u64 % MODULUS) as u32;
        Self {
            x: if x == 0 { 1 } else { x },
        }
    }

    pub fn next_u32(&mut self) -> u32 {
        self.x = ((self.x as u64 * MULTIPLIER) % MODULUS) as u32;
        self.x
    }

    /// `generate_canonical<float, 24>`: one draw over `float(max - min) + 1`, which rounds to 2^31,
    /// so the result is in `[0, 1]` — it can round to exactly 1, as libc++'s can.
    pub fn canonical_f32(&mut self) -> f32 {
        let rp = (Self::MAX - Self::MIN) as f32 + 1.0;
        let sp = (self.next_u32() - Self::MIN) as f32;
        sp / rp
    }

    /// `uniform_real_distribution<float>(a, b)(engine)`: `(b - a) * canonical + a`, fused.
    pub fn uniform_f32(&mut self, a: f32, b: f32) -> f32 {
        let canonical = self.canonical_f32();
        zonus_dsp::contract::mul_add(b - a, canonical, a)
    }
}

impl Default for MinStdRand {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SEED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_minstd_rand() {
        // The C++ standard pins it: the 10000th draw of a default-constructed minstd_rand is 399268537.
        let mut g = MinStdRand::default();
        let mut last = 0;
        for _ in 0..10_000 {
            last = g.next_u32();
        }
        println!("10000th draw {last} (want 399268537)");
        assert_eq!(last, 399_268_537);
    }
}
