//! A random number generator for code that needs its own repeatable sequence.

/// Pierre L'Ecuyer's multiplier for 128 bits.
const MULTIPLIER: u128 = 0x12e1_5e35_b500_f16e_2e71_4eb2_b379_16a5;

/// A Lehmer generator: each state is the previous one times a constant, modulo
/// 2^128. The state is odd, and repeats after 2^126 numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lehmer(u128);

impl Lehmer {
    /// Continues from a state.
    pub fn new(state: u128) -> Self {
        Self(state)
    }

    /// The state to continue from later.
    pub fn state(self) -> u128 {
        self.0
    }

    /// The next 64 random bits.
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(MULTIPLIER);
        // The engine takes the lower half of the state, with its words swapped.
        (self.0 as u64).rotate_left(32)
    }

    /// The next number from 0 to 1.
    pub fn unit(&mut self) -> f32 {
        self.bits() as f32 / 2.0_f32.powi(64)
    }

    /// The next number from -1 to 1.
    pub fn signed(&mut self) -> f32 {
        self.bits() as i64 as f32 / 2.0_f32.powi(63)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_stay_in_range_and_are_balanced() {
        let mut random = Lehmer::new(1);
        for _ in 0..10 {
            random.bits(); // the first few after such a small state are small too
        }
        let mut sums = [0.0_f64; 2];
        for _ in 0..10_000 {
            let (unit, signed) = (random.unit(), random.signed());
            assert!((0.0..=1.0).contains(&unit) && (-1.0..=1.0).contains(&signed));
            sums[0] += f64::from(unit) / 10_000.0;
            sums[1] += f64::from(signed) / 10_000.0;
        }
        assert!((sums[0] - 0.5).abs() < 0.02 && sums[1].abs() < 0.02);
    }
}
