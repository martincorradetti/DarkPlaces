use std::hint::black_box;

use dp_ffi::fractalnoise::*;
use dp_oracle::{Rng, fractalnoise::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    let (mut c, mut rust) = (vec![0; 128 * 128], vec![0; 128 * 128]);
    bench.compare(
        "fractalnoise 128x128",
        // SAFETY: the image has room for 128 rows of 128 pixels.
        &mut || unsafe { c_fractalnoise(black_box(c.as_mut_ptr()), 128, 4) },
        // SAFETY: as above.
        &mut || unsafe { fractalnoise(black_box(rust.as_mut_ptr()), 128, 4) },
    );
    bench.compare(
        "fractalnoisequick 8x8",
        // SAFETY: as above, and this uses less of it.
        &mut || unsafe { c_fractalnoisequick(black_box(c.as_mut_ptr()), 8, 4) },
        // SAFETY: as above.
        &mut || unsafe { fractalnoisequick(black_box(rust.as_mut_ptr()), 8, 4) },
    );
    let mut rng = Rng(1);
    let points: Vec<[f32; 4]> = (0..256)
        .map(|_| std::array::from_fn(|_| (rng.signed() * 4_000.0) as f32))
        .collect();
    bench.compare(
        "noise4f 256 points",
        &mut || {
            for &[x, y, z, w] in &points {
                // SAFETY: has no requirements.
                black_box(unsafe { c_noise4f(x, y, z, w) });
            }
        },
        &mut || {
            for &[x, y, z, w] in &points {
                black_box(noise4f(x, y, z, w));
            }
        },
    );
}
