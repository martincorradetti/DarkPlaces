//! `curves.c` against its Rust replacement. Floats are compared bit for bit.

use dp_ffi::curves::*;
use dp_geometry::patch::Tessellation;
use dp_oracle::{Rng, curves::*};

struct Surface {
    width: i32,
    height: i32,
    values: Vec<f32>,
}

/// A grid of 3 to 11 by 3 to 11 control points: noise, or a smooth sheet with
/// flat parts.
fn surface(rng: &mut Rng, components: usize) -> Surface {
    let [width, height] = [0; 2].map(|_| 3 + 2 * rng.below(5) as i32);
    let smooth = rng.below(2) == 0;
    let bend = rng.signed() * 32.0;
    let mut values = Vec::new();
    for y in 0..height {
        for x in 0..width {
            for component in 0..components {
                values.push(match (smooth, component) {
                    (false, _) => rng.signed() * 256.0,
                    (true, 0) => f64::from(x) * 16.0,
                    (true, 1) => f64::from(y) * 16.0,
                    (true, _) if x < 4 => 0.0,
                    (true, _) => bend * f64::from(x * x),
                } as f32);
            }
        }
    }
    Surface {
        width,
        height,
        values,
    }
}

fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn dimensions_match() {
    for size in 1..40 {
        for tess in -2..70 {
            // SAFETY: takes no pointers.
            let expected = unsafe { c_Q3PatchDimForTess(size, tess) };
            assert_eq!(Q3PatchDimForTess(size, tess), expected, "{size} {tess}");
        }
    }
}

#[test]
fn tessellation_factors_match() {
    let mut rng = Rng(8);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..50_000 {
        let components = 1 + rng.below(4);
        let s = surface(&mut rng, components);
        let tolerance = match rng.below(20) {
            0 => 0.0,
            1 => -1.0,
            2 => 1e-30,
            3 => 1e9,
            _ => (rng.signed().abs() * 20.0) as f32,
        };
        let args = (
            s.width,
            s.height,
            components as i32,
            s.values.as_ptr(),
            tolerance,
        );
        // SAFETY: the sizes describe the vector.
        unsafe {
            let x = Q3PatchTesselationOnX(args.0, args.1, args.2, args.3, args.4);
            let y = Q3PatchTesselationOnY(args.0, args.1, args.2, args.3, args.4);
            assert_eq!(
                x,
                c_Q3PatchTesselationOnX(args.0, args.1, args.2, args.3, args.4),
                "{tolerance}"
            );
            assert_eq!(
                y,
                c_Q3PatchTesselationOnY(args.0, args.1, args.2, args.3, args.4),
                "{tolerance}"
            );
            seen.extend([x, y]);
        }
    }
    assert!((0..6).all(|tess| seen.contains(&tess)), "{seen:?}");
}

#[test]
fn tessellated_points_match() {
    let mut rng = Rng(9);
    for case in 0..5_000 {
        let components = 1 + rng.below(6);
        let s = surface(&mut rng, components);
        let [tess_x, tess_y] =
            [0; 2].map(|_| rng.below(if case % 10 == 0 { 40 } else { 9 }) as i32);
        let points =
            (Q3PatchDimForTess(s.width, tess_x) * Q3PatchDimForTess(s.height, tess_y)) as usize;
        // Sometimes the points are part of a larger structure.
        let floats = components + rng.below(2) * 3;
        let run = |rust: bool| {
            let mut out = vec![-7.5_f32; points * floats];
            let f = if rust {
                Q3PatchTesselateFloat
            } else {
                c_Q3PatchTesselateFloat
            };
            // SAFETY: the sizes and strides describe the two vectors.
            unsafe {
                f(
                    components as i32,
                    4 * floats as i32,
                    out.as_mut_ptr(),
                    s.width,
                    s.height,
                    4 * components as i32,
                    s.values.as_ptr().cast_mut(),
                    tess_x,
                    tess_y,
                );
            }
            bits(&out)
        };
        assert_eq!(
            run(true),
            run(false),
            "case {case}: {}x{} at {tess_x}x{tess_y}",
            s.width,
            s.height
        );
    }
}

#[test]
fn triangles_match() {
    for width in 1..20 {
        for height in 1..20 {
            let run = |rust: bool| {
                let mut out = vec![-1; ((width - 1) * (height - 1) * 6) as usize];
                let f = if rust {
                    Q3PatchTriangleElements
                } else {
                    c_Q3PatchTriangleElements
                };
                // SAFETY: room for six elements per cell.
                unsafe { f(out.as_mut_ptr(), width, height, 100) };
                out
            };
            assert_eq!(run(true), run(false), "{width}x{height}");
        }
    }
}

#[test]
fn matching_neighbours_match() {
    let mut rng = Rng(10);
    let mut changes = 0;
    for case in 0..50_000 {
        let a = surface(&mut rng, 3);
        let mut b = surface(&mut rng, 3);
        // Copy an edge of one to the other, in any orientation, slightly off.
        let edge = |rng: &mut Rng, s: &Surface| {
            let (w, h) = (s.width as usize, s.height as usize);
            let mut edge: Vec<usize> = match rng.below(4) {
                0 => (0..w).collect(),
                1 => (0..w).map(|x| (h - 1) * w + x).collect(),
                2 => (0..h).map(|y| y * w).collect(),
                _ => (0..h).map(|y| y * w + w - 1).collect(),
            };
            if rng.below(2) == 0 {
                edge.reverse();
            }
            edge
        };
        let error = [0.0, 0.04, 0.06][rng.below(3)];
        for (from, to) in edge(&mut rng, &a).into_iter().zip(edge(&mut rng, &b)) {
            for i in 0..3 {
                b.values[3 * to + i] = a.values[3 * from + i] + error;
            }
        }
        let mut info = |s: &Surface| PatchInfo {
            xsize: s.width,
            ysize: s.height,
            lods: [(); 2].map(|()| Tessellation {
                x: rng.below(8) as i32,
                y: rng.below(8) as i32,
            }),
        };
        let infos = [info(&a), info(&b)];
        let run = |rust: bool| {
            let [mut one, mut two] = infos;
            let f = if rust {
                Q3PatchAdjustTesselation
            } else {
                c_Q3PatchAdjustTesselation
            };
            // SAFETY: the structures describe the vectors.
            let changed = unsafe {
                f(
                    3,
                    &mut one,
                    a.values.as_ptr().cast_mut(),
                    &mut two,
                    b.values.as_ptr().cast_mut(),
                )
            };
            (changed, one, two)
        };
        let expected = run(false);
        assert_eq!(run(true), expected, "case {case}");
        changes += expected.0;
    }
    assert!(changes > 10_000, "{changes}");
}
