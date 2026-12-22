//! `polygon.c` against its Rust replacement. All comparisons are bit for bit.

use core::ptr::null_mut;

use dp_ffi::polygon::*;
use dp_oracle::{Rng, polygon::*};

const CASES: usize = 200_000;
/// Marks output that must stay untouched.
const UNTOUCHED: f32 = -12345.5;

/// The same tests for the float and the double functions.
macro_rules! polygon_tests {
    ($module:ident, $float:ty, $quad:ident, $clip:ident, $divide:ident,
     $c_quad:ident, $c_clip:ident, $c_divide:ident) => {
        mod $module {
            use super::*;

            /// NaN compares equal to any NaN: which one an operation returns
            /// isn't specified in C or in Rust.
            fn bits(values: &[$float]) -> Vec<u64> {
                values
                    .iter()
                    .map(|v| {
                        if v.is_nan() {
                            u64::MAX
                        } else {
                            v.to_bits().into()
                        }
                    })
                    .collect()
            }

            /// Mostly unit normals, with axis aligned, tiny and zero ones mixed in.
            fn normal(rng: &mut Rng) -> [$float; 3] {
                let v = [rng.signed(), rng.signed(), rng.signed()];
                match rng.below(10) {
                    0 | 1 => {
                        let mut axis = [0.0; 3];
                        axis[rng.below(3)] = if rng.below(2) == 0 { 1.0 } else { -1.0 };
                        axis
                    }
                    2 => v.map(|x| (x * 1e-6) as $float),
                    3 if rng.below(20) == 0 => [0.0; 3],
                    _ => {
                        let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                        v.map(|x| (x / length) as $float)
                    }
                }
            }

            /// Polygons with 0 to 12 points. Coordinates are often whole
            /// numbers, so that points land exactly on planes.
            fn points(rng: &mut Rng) -> Vec<$float> {
                let whole = rng.below(2) == 0;
                (0..3 * rng.below(13))
                    .map(|_| {
                        let v = rng.signed() * 64.0;
                        (if whole { v.round() } else { v }) as $float
                    })
                    .collect()
            }

            #[test]
            fn quad_matches() {
                let mut rng = Rng(6);
                for _ in 0..CASES {
                    let [x, y, z] = normal(&mut rng);
                    let dist = (rng.signed() * 4096.0) as $float;
                    let size = [1024.0, 1024.0 * 1024.0 * 1024.0][rng.below(2)];
                    let (mut c, mut rust) = ([0.0; 12], [0.0; 12]);
                    // SAFETY: both outputs have 12 values.
                    unsafe {
                        $c_quad(c.as_mut_ptr(), x, y, z, dist, size);
                        $quad(rust.as_mut_ptr(), x, y, z, dist, size);
                    }
                    assert_eq!(bits(&rust), bits(&c), "{:?}", (x, y, z, dist, size));
                }
            }

            #[test]
            fn clip_and_divide_match() {
                let mut rng = Rng(7);
                let (mut splits, mut on_plane, mut truncated) = (0, 0, 0);
                for case in 0..CASES {
                    let input = points(&mut rng);
                    let n = (input.len() / 3) as i32;
                    let [x, y, z] = normal(&mut rng);
                    let mut dist = (rng.signed() * 48.0) as $float;
                    if rng.below(2) == 0 {
                        dist = dist.round();
                    }
                    let epsilon = [0.0, 1.0 / 32.0, 1.0 / 64.0][rng.below(3)];
                    // Up to 24 points can come out; often allow fewer.
                    let max = |rng: &mut Rng| rng.below(30) as i32 - 2;
                    let (front_max, back_max) = (max(&mut rng), max(&mut rng));

                    let blank = [UNTOUCHED as $float; 90];
                    let run = |rust: bool| {
                        let (mut front, mut back, mut clipped) = (blank, blank, blank);
                        let (mut fronts, mut backs, mut ons) = (-1, -1, -1);
                        let divide = if rust { $divide } else { $c_divide };
                        let clip = if rust { $clip } else { $c_clip };
                        // SAFETY: the input has n points and the outputs have
                        // 30, which is more than either maximum.
                        let count = unsafe {
                            divide(
                                n,
                                input.as_ptr(),
                                x,
                                y,
                                z,
                                dist,
                                epsilon,
                                front_max,
                                front.as_mut_ptr(),
                                &mut fronts,
                                back_max,
                                back.as_mut_ptr(),
                                &mut backs,
                                &mut ons,
                            );
                            clip(
                                n,
                                input.as_ptr(),
                                x,
                                y,
                                z,
                                dist,
                                epsilon,
                                front_max,
                                clipped.as_mut_ptr(),
                            )
                        };
                        (
                            bits(&front),
                            bits(&back),
                            bits(&clipped),
                            [fronts, backs, ons, count],
                        )
                    };
                    let (c, rust) = (run(false), run(true));
                    assert_eq!(rust, c, "case {case}");

                    let [fronts, backs, ons, _] = c.3;
                    splits += usize::from(fronts > 2 && backs > 2);
                    on_plane += usize::from(ons > 0);
                    truncated += usize::from(fronts > front_max || backs > back_max);
                }
                // The comparison means little unless the interesting paths ran.
                assert!(splits > CASES / 10, "{splits} splits");
                assert!(on_plane > CASES / 10, "{on_plane} on the plane");
                assert!(truncated > CASES / 10, "{truncated} truncated");
            }

            /// `collision.c` passes null for everything it doesn't need.
            #[test]
            fn unused_outputs_may_be_null() {
                let quad = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
                // SAFETY: outputs are null with a maximum of zero.
                unsafe {
                    $divide(
                        4,
                        quad.as_ptr(),
                        1.0,
                        0.0,
                        0.0,
                        0.5,
                        0.1,
                        0,
                        null_mut(),
                        null_mut(),
                        0,
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    );
                    assert_eq!(
                        $clip(4, quad.as_ptr(), 1.0, 0.0, 0.0, 0.5, 0.1, 0, null_mut()),
                        4
                    );
                }
            }
        }
    };
}

polygon_tests!(
    single,
    f32,
    PolygonF_QuadForPlane,
    PolygonF_Clip,
    PolygonF_Divide,
    c_PolygonF_QuadForPlane,
    c_PolygonF_Clip,
    c_PolygonF_Divide
);
polygon_tests!(
    double,
    f64,
    PolygonD_QuadForPlane,
    PolygonD_Clip,
    PolygonD_Divide,
    c_PolygonD_QuadForPlane,
    c_PolygonD_Clip,
    c_PolygonD_Divide
);
