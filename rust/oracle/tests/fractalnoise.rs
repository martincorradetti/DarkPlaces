//! `fractalnoise.c` against its Rust replacement. Both draw from the C library's
//! random sequence, so they have to ask for the same numbers in the same order.

use std::ffi::{c_int, c_uint};
use std::sync::{Mutex, PoisonError};

use dp_ffi::fractalnoise::*;
use dp_oracle::{Rng, console, fractalnoise::*};

type Fill = unsafe extern "C" fn(*mut u8, c_int, c_int);

/// The random sequence is shared by all threads on some platforms.
static SEQUENCE: Mutex<()> = Mutex::new(());

/// The image, the console output, and the random number that comes next.
fn run(f: Fill, seed: c_uint, size: c_int, grid: c_int) -> (Vec<u8>, Vec<u8>, c_int) {
    // One extra row shows writes behind the end.
    let mut image = vec![0x77; (size.max(0) * (size.max(0) + 1)) as usize + 1];
    // SAFETY: the image is large enough, and the caller holds the lock.
    unsafe {
        srand(seed);
        f(image.as_mut_ptr(), size, grid);
        (image, console(), rand())
    }
}

#[test]
fn images_match() {
    let _lock = SEQUENCE.lock().unwrap_or_else(PoisonError::into_inner);
    for (c, rust) in [
        (c_fractalnoise as Fill, fractalnoise as Fill),
        (c_fractalnoisequick, fractalnoisequick),
    ] {
        for size in (0..=9).map(|power| 1 << power) {
            for grid in (0..=10).map(|power| 1 << power) {
                for seed in 0..if size > 64 { 5 } else { 50 } {
                    let expected = run(c, seed, size, grid);
                    assert!(expected.1.is_empty());
                    assert!(
                        run(rust, seed, size, grid) == expected,
                        "size {size}, grid {grid}, seed {seed}"
                    );
                }
            }
        }
    }
}

#[test]
fn wrong_sizes_are_reported() {
    let _lock = SEQUENCE.lock().unwrap_or_else(PoisonError::into_inner);
    for (c, rust) in [
        (c_fractalnoise as Fill, fractalnoise as Fill),
        (c_fractalnoisequick, fractalnoisequick),
    ] {
        for (size, grid) in [(0, 1), (-4, 1), (12, 4), (16, 0), (16, -2), (16, 6), (3, 3)] {
            let expected = run(c, 1, size, grid);
            assert!(!expected.1.is_empty());
            assert_eq!(
                run(rust, 1, size, grid),
                expected,
                "size {size}, grid {grid}"
            );
        }
    }
}

#[test]
fn smooth_noise_matches() {
    let _lock = SEQUENCE.lock().unwrap_or_else(PoisonError::into_inner);
    // The first call draws the values that all later ones use.
    // SAFETY: holds the lock.
    let first = |f: &dyn Fn() -> f32| unsafe {
        srand(7);
        (f().to_bits(), rand())
    };
    // SAFETY: has no requirements besides the lock.
    let c = |[x, y, z, w]: [f32; 4]| unsafe { c_noise4f(x, y, z, w) };
    let rust = |[x, y, z, w]: [f32; 4]| noise4f(x, y, z, w);
    let start = [0.5, 1.25, -3.75, 100.0];
    assert_eq!(first(&|| rust(start)), first(&|| c(start)));

    let mut rng = Rng(17);
    for case in 0..2_000_000 {
        // Between cells, across a map, and up to the largest that C defines.
        let scale = [2.0, 300.0, 40_000.0, 2_147_483_000.0][case % 4];
        let point = std::array::from_fn(|_| {
            let value = (rng.signed() * scale) as f32;
            if rng.below(8) == 0 {
                value.round()
            } else {
                value
            }
        });
        assert_eq!(rust(point).to_bits(), c(point).to_bits(), "{point:?}");
    }
}
