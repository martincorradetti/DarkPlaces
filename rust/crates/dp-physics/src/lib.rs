//! How things move through the world.
//!
//! Results must match the original C code bit for bit, because all machines in a game
//! and recorded demos rely on them. So the order of floating point operations here is
//! deliberate.

#![forbid(unsafe_code)]

pub mod monster;
pub mod stuck;

/// Converts a number to an integer. What doesn't fit becomes the smallest, as with C on
/// x86. C leaves that undefined.
pub fn whole(x: impl Into<f64>) -> i32 {
    let x = x.into();
    if x > -2_147_483_649.0 && x < 2_147_483_648.0 {
        x as i32
    } else {
        i32::MIN
    }
}

#[cfg(test)]
mod tests {
    use super::whole;

    #[test]
    fn numbers_that_do_not_fit() {
        assert_eq!(
            [1e10, -1e10, f64::NAN, 2_147_483_648.0].map(whole),
            [i32::MIN; 4]
        );
        assert_eq!([-5.9, 5.9, 2_147_483_647.5].map(whole), [-5, 5, i32::MAX]);
        assert_eq!(
            [-2_147_483_648.5, f64::from(i32::MIN)].map(whole),
            [i32::MIN; 2]
        );
    }
}
