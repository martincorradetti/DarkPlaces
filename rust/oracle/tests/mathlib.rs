//! `mathlib.c` against its Rust replacement, bit for bit.

use std::ffi::CString;
use std::ptr::null;

use dp_ffi::mathlib::*;
use dp_math::plane::Plane;
use dp_math::vector::{Transform, Vec3};
use dp_oracle::{Rng, console, mathlib::*};

const CASES: usize = 300_000;

/// A coordinate or angle: ordinary, a round number, tiny, or huge.
fn number(rng: &mut Rng) -> f32 {
    let x = rng.signed();
    match rng.below(10) {
        0 => 0.0,
        1 => -0.0,
        2 => (x * 8.0).round() as f32 * 45.0,
        3 => (x * 1e-30) as f32,
        4 => (x * 1e15) as f32,
        5 => x as f32,
        _ => (x * 720.0) as f32,
    }
}

fn vector(rng: &mut Rng) -> Vec3 {
    std::array::from_fn(|_| number(rng))
}

/// The bits, so that signs of zeros count. All values that aren't numbers are the
/// same.
fn bits<const N: usize>(values: [f32; N]) -> [u32; N] {
    values.map(|x| if x.is_nan() { f32::NAN } else { x }.to_bits())
}

#[test]
fn tables_match() {
    // SAFETY: C only writes to its table here, and this is the only test that uses it.
    unsafe {
        c_Mathlib_Init();
        Mathlib_Init();
        assert_eq!(bits(ixtable), bits(c_ixtable));
        assert_eq!(vec3_origin, c_vec3_origin);
        assert_eq!(m_bytenormals.map(bits), c_m_bytenormals.map(bits));
    }
    assert!(console().is_empty(), "the self-test of the C file failed");
}

#[test]
fn directions_match() {
    let mut rng = Rng(18);
    for _ in 0..CASES {
        let angles = vector(&mut rng);
        let max = [0.0, 30.0, 45.0, 60.0, 80.0, 89.9][rng.below(6)];
        // Each output is left out in some cases, and has to stay as it is then.
        let wanted = rng.below(8);
        let run = |f: &dyn Fn(*const Vec3, [*mut Vec3; 3])| {
            let mut out = [[7.0_f32; 3]; 3];
            let mut pointers = out.each_mut().map(|v| v as *mut Vec3);
            for (i, pointer) in pointers.iter_mut().enumerate() {
                if wanted >> i & 1 == 0 {
                    *pointer = std::ptr::null_mut();
                }
            }
            f(&angles, pointers);
            out.map(bits)
        };
        // SAFETY: all pointers are valid or null, here and below.
        let (c, rust) = unsafe {
            (
                run(&|a, [f, r, u]| c_AngleVectors(a, f, r, u)),
                run(&|a, [f, r, u]| AngleVectors(a, f, r, u)),
            )
        };
        assert_eq!(rust, c, "{angles:?}");
        // SAFETY: see above.
        let (c, rust) = unsafe {
            (
                run(&|a, [f, l, u]| c_AngleVectorsFLU(a, f, l, u)),
                run(&|a, [f, l, u]| AngleVectorsFLU(a, f, l, u)),
            )
        };
        assert_eq!(rust, c, "left, {angles:?}");
        // SAFETY: see above.
        let (c, rust) = unsafe {
            (
                run(&|a, [f, l, u]| c_AngleVectorsDuke3DFLU(a, f, l, u, max)),
                run(&|a, [f, l, u]| AngleVectorsDuke3DFLU(a, f, l, u, max)),
            )
        };
        assert_eq!(rust, c, "sheared to {max}, {angles:?}");
    }
}

#[test]
fn angles_match() {
    let mut rng = Rng(19);
    for _ in 0..CASES {
        let (forward, up) = (vector(&mut rng), vector(&mut rng));
        let up = if rng.below(3) == 0 {
            null()
        } else {
            &raw const up
        };
        let flip = rng.below(2) == 0;
        let (mut c, mut rust) = ([0.0; 3], [0.0; 3]);
        // SAFETY: all pointers are valid, or null where that is allowed.
        unsafe {
            c_AnglesFromVectors(&mut c, &forward, up, flip);
            AnglesFromVectors(&mut rust, &forward, up, flip);
        }
        assert_eq!(bits(rust), bits(c), "{forward:?}, {flip}");
    }
}

#[test]
fn vectors_match() {
    let mut rng = Rng(20);
    for _ in 0..CASES {
        let forward = vector(&mut rng);
        let (mut c, mut rust) = ([[0.0; 3]; 3], [[0.0; 3]; 3]);
        (c[2], rust[2]) = (forward, forward);
        // SAFETY: all pointers are valid.
        unsafe {
            let [right, up, v] = &mut c;
            c_VectorVectors(&forward, right, up);
            let length = c_VectorNormalizeLength(v);
            let [right, up, v] = &mut rust;
            VectorVectors(&forward, right, up);
            assert_eq!(bits([VectorNormalizeLength(v)]), bits([length]));
        }
        assert_eq!(rust.map(bits), c.map(bits), "{forward:?}");
    }
}

#[test]
fn planes_match() {
    let mut rng = Rng(21);
    let mut seen = [0; 4];
    for case in 0..CASES {
        let mut normal = vector(&mut rng);
        if case % 3 == 0 {
            normal = [0.0; 3];
            normal[rng.below(3)] = [1.0, -1.0][rng.below(2)];
        }
        let plane = Plane {
            normal,
            dist: number(&mut rng),
            axis: 77,
            signs: 77,
        };
        let (mut c, mut rust) = (plane, plane);
        // SAFETY: both are valid.
        unsafe {
            c_PlaneClassify(&mut c);
            PlaneClassify(&mut rust);
        }
        assert_eq!(rust, c);
        let centre = normal.map(|x| x * plane.dist);
        let half: Vec3 = std::array::from_fn(|_| rng.signed().abs() as f32 * 50.0);
        let mins: Vec3 = std::array::from_fn(|i| centre[i] - half[i]);
        let maxs: Vec3 = std::array::from_fn(|i| centre[i] + half[i]);
        for (mins, maxs) in [(mins, maxs), (vector(&mut rng), vector(&mut rng))] {
            // SAFETY: all three are valid.
            let expected = unsafe { c_BoxOnPlaneSide(&mins, &maxs, &c) };
            // SAFETY: as above.
            let sides = unsafe { BoxOnPlaneSide(&mins, &maxs, &rust) };
            assert_eq!(sides, expected, "{plane:?} {mins:?} {maxs:?}");
            seen[sides as usize] += 1;
        }
    }
    assert!(seen[1..].iter().all(|&n| n > CASES / 50), "{seen:?}");
}

#[test]
fn boxes_and_transforms_match() {
    let mut rng = Rng(22);
    for _ in 0..CASES / 10 {
        let count = 1 + rng.below(20);
        let points: Vec<Vec3> = (0..count).map(|_| vector(&mut rng)).collect();
        // A count of zero still reads the first point.
        let count = if count == 1 { rng.below(2) } else { count } as i32;
        let (mut c, mut rust) = ([[0.0; 3]; 2], [[0.0; 3]; 2]);
        // SAFETY: there are that many points, and all pointers are valid.
        unsafe {
            let [mins, maxs] = &mut c;
            c_BoxFromPoints(mins, maxs, count, points.as_ptr());
            let [mins, maxs] = &mut rust;
            BoxFromPoints(mins, maxs, count, points.as_ptr());
        }
        assert_eq!(rust.map(bits), c.map(bits), "{points:?}");

        let mut transform =
            || -> Transform { std::array::from_fn(|_| std::array::from_fn(|_| number(&mut rng))) };
        let (a, b) = (transform(), transform());
        let (mut c, mut rust) = ([[0.0; 4]; 3], [[0.0; 4]; 3]);
        // SAFETY: all pointers are valid.
        unsafe {
            c_R_ConcatTransforms(&a, &b, &mut c);
            R_ConcatTransforms(&a, &b, &mut rust);
        }
        assert_eq!(rust.map(bits), c.map(bits), "{a:?} {b:?}");
    }
}

#[test]
fn matrices_print_the_same() {
    let mut rng = Rng(23);
    for _ in 0..1_000 {
        let matrix = std::array::from_fn(|_| std::array::from_fn(|_| number(&mut rng)));
        // SAFETY: the matrix is valid.
        let expected = unsafe {
            c_Matrix4x4_Print(&matrix);
            console()
        };
        // SAFETY: as above.
        unsafe { Matrix4x4_Print(&matrix) };
        assert_eq!(console(), expected);
    }
}

#[test]
fn texts_give_the_same_vectors() {
    let mut rng = Rng(24);
    let parts: [&str; 28] = [
        "'", "'", " ", " ", " ", "\t", "\n", "0", "1", "25", "-3", "+4", ".5", "-.0", ".0",
        "0x1p3", "1e5", "1e-60", "1e60", "nan", "inf", "-", "+", ".", "x", "\"", "\u{e9}",
        "12.375",
    ];
    for _ in 0..CASES {
        let text: String = (0..rng.below(12))
            .map(|_| parts[rng.below(parts.len())])
            .collect();
        let c_text = CString::new(text.as_str()).unwrap();
        let (mut c, mut rust) = ([7.0; 3], [7.0; 3]);
        // SAFETY: the text is terminated and the vectors are writable.
        let stopped = unsafe {
            (
                Math_atov(c_text.as_ptr(), &mut rust),
                c_Math_atov(c_text.as_ptr(), &mut c),
            )
        };
        assert_eq!(stopped.0, stopped.1, "{text:?}");
        assert_eq!(bits(rust), bits(c), "{text:?}");
    }
}

#[test]
fn powers_and_frames_match() {
    let mut rng = Rng(25);
    let near = |power: u32| (1_u32 << power).wrapping_sub(2)..=(1_u32 << power) + 2;
    for value in (0..32).flat_map(near).chain([u32::MAX]) {
        // SAFETY: has no requirements.
        assert_eq!(CeilPowerOf2(value), unsafe { c_CeilPowerOf2(value) });
    }
    for _ in 0..CASES {
        let t = rng.signed() * [10.0, 1e5, 2e9][rng.below(3)];
        let t = if rng.below(4) == 0 { t.round() } else { t };
        let frames = [0, 1, 2, 3, 7, 10, 64, -4][rng.below(8)];
        // SAFETY: has no requirements.
        let expected = unsafe { c_LoopingFrameNumberFromDouble(t, frames) };
        assert_eq!(
            LoopingFrameNumberFromDouble(t, frames),
            expected,
            "{t} {frames}"
        );
    }
}

#[test]
fn random_sequences_match() {
    let mut rng = Rng(26);
    for case in 0..200 {
        let s: [u32; 4] = std::array::from_fn(|_| if case < 20 { 0 } else { rng.bits() as u32 });
        // SAFETY: all zeros is a valid seed, which is overwritten at once.
        let (mut c, mut rust): (RandomSeed, RandomSeed) = unsafe { std::mem::zeroed() };
        // SAFETY: both seeds are valid, here and below.
        unsafe {
            c_Math_RandomSeed_FromInts(&mut c, s[0], s[1], s[2], s[3]);
            Math_RandomSeed_FromInts(&mut rust, s[0], s[1], s[2], s[3]);
        }
        for _ in 0..5_000 {
            // SAFETY: see above.
            let (expected, value) = unsafe {
                if rng.below(2) == 0 {
                    (c_Math_randomf(&mut c), Math_randomf(&mut rust))
                } else {
                    (c_Math_crandomf(&mut c), Math_crandomf(&mut rust))
                }
            };
            assert_eq!(value.to_bits(), expected.to_bits());
            assert_eq!(rust, c);
        }
    }
}
