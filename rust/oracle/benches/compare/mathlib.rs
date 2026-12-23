use std::hint::black_box;

use dp_ffi::mathlib::*;
use dp_math::plane::Plane;
use dp_math::vector::{Transform, Vec3};
use dp_oracle::{Rng, mathlib::*};

use crate::Bench;

const COUNT: usize = 256;

pub fn run(bench: &Bench) {
    let mut rng = Rng(1);
    let mut vectors = |scale: f64| -> Vec<Vec3> {
        (0..COUNT)
            .map(|_| std::array::from_fn(|_| (rng.signed() * scale) as f32))
            .collect()
    };
    let (points, sizes, directions) = (vectors(1_000.0), vectors(100.0), vectors(1.0));

    let angles: Vec<Vec3> = vectors(180.0).iter().map(|a| [a[0], a[1], 0.0]).collect();
    // Two copies of every loop, for the C and the Rust function.
    macro_rules! compare {
        ($name:literal, $c:ident, $rust:ident, |$f:ident, $i:ident| $call:expr) => {{
            macro_rules! timed {
                ($function:ident) => {
                    &mut || {
                        for $i in 0..COUNT {
                            let $f = $function;
                            // SAFETY: all pointers are to values that live long enough.
                            black_box(unsafe { $call });
                        }
                    }
                };
            }
            bench.compare($name, timed!($c), timed!($rust));
        }};
    }

    compare!("AngleVectors, 256", c_AngleVectors, AngleVectors, |f, i| {
        let mut out = [[0.0; 3]; 3];
        let [forward, right, up] = &mut out;
        f(&angles[i], forward, right, up);
        out
    });
    compare!(
        "AngleVectors with roll, 256",
        c_AngleVectors,
        AngleVectors,
        |f, i| {
            let mut out = [[0.0; 3]; 3];
            let [forward, right, up] = &mut out;
            f(&sizes[i], forward, right, up);
            out
        }
    );
    compare!(
        "AnglesFromVectors, 256",
        c_AnglesFromVectors,
        AnglesFromVectors,
        |f, i| {
            let mut out = [0.0; 3];
            f(&mut out, &directions[i], &points[i], false);
            out
        }
    );
    compare!(
        "VectorVectors, 256",
        c_VectorVectors,
        VectorVectors,
        |f, i| {
            let mut out = [[0.0; 3]; 2];
            let [right, up] = &mut out;
            f(&directions[i], right, up);
            out
        }
    );
    compare!(
        "VectorNormalizeLength, 256",
        c_VectorNormalizeLength,
        VectorNormalizeLength,
        |f, i| {
            let mut v = points[i];
            (f(&mut v), v)
        }
    );

    let planes: Vec<Plane> = (0..COUNT)
        .map(|i| {
            let mut plane = Plane {
                normal: directions[i],
                dist: points[i][0] / 10.0,
                ..Default::default()
            };
            if i % 2 == 0 {
                plane.normal = [0.0; 3];
                plane.normal[i / 2 % 3] = 1.0;
            }
            plane.classify();
            plane
        })
        .collect();
    let boxes: Vec<[Vec3; 2]> = (0..COUNT)
        .map(|i| {
            let half = sizes[i].map(f32::abs);
            let centre = points[i].map(|x| x / 5.0);
            [
                std::array::from_fn(|n| centre[n] - half[n]),
                std::array::from_fn(|n| centre[n] + half[n]),
            ]
        })
        .collect();
    compare!(
        "BoxOnPlaneSide, 256",
        c_BoxOnPlaneSide,
        BoxOnPlaneSide,
        |f, i| { f(&boxes[i][0], &boxes[i][1], &planes[i]) }
    );
    compare!(
        "BoxFromPoints 8 points, 256",
        c_BoxFromPoints,
        BoxFromPoints,
        |f, i| {
            let mut out = [[0.0; 3]; 2];
            let [mins, maxs] = &mut out;
            f(mins, maxs, 8, points[i.min(COUNT - 8)..].as_ptr());
            out
        }
    );

    let transforms: Vec<Transform> = (0..COUNT)
        .map(|i| {
            std::array::from_fn(|row| {
                let [x, y, z] = directions[(i + row) % COUNT];
                [x, y, z, points[i][row]]
            })
        })
        .collect();
    compare!(
        "R_ConcatTransforms, 256",
        c_R_ConcatTransforms,
        R_ConcatTransforms,
        |f, i| {
            let mut out = [[0.0; 4]; 3];
            f(&transforms[i], &transforms[COUNT - 1 - i], &mut out);
            out
        }
    );
    // SAFETY: all zeros is a valid seed, which is overwritten at once.
    let mut seed: RandomSeed = unsafe { std::mem::zeroed() };
    // SAFETY: the seed is valid.
    unsafe { Math_RandomSeed_FromInts(&mut seed, 1, 2, 3, 4) };
    compare!(
        "Math_crandomf, 256",
        c_Math_crandomf,
        Math_crandomf,
        |f, i| {
            let mut seed = seed;
            (i, f(&mut seed), seed)
        }
    );
    let text = c"'12.5 -300 0.25'".as_ptr();
    compare!("Math_atov, 256", c_Math_atov, Math_atov, |f, i| {
        let mut out = [0.0; 3];
        (i, f(text, &mut out), out)
    });
}
