//! `matrixlib.c` against its Rust replacement, bit for bit.

use dp_ffi::matrixlib::*;
use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_oracle::{Rng, matrixlib::*};

const CASES: usize = 200_000;

/// A coordinate, factor or angle: ordinary, a round number, tiny, or huge.
fn number(rng: &mut Rng) -> f32 {
    let x = rng.signed();
    match rng.below(20) {
        0 | 1 => 0.0,
        2 => -0.0,
        3 | 4 => (x * 8.0).round() as f32 * 45.0,
        5 => (x * 1e-30) as f32,
        6 => (x * 1e15) as f32,
        7..12 => x as f32,
        _ => (x * 720.0) as f32,
    }
}

fn numbers<const N: usize>(rng: &mut Rng) -> [f32; N] {
    std::array::from_fn(|_| number(rng))
}

fn wide<const N: usize>(rng: &mut Rng) -> [f64; N] {
    // Not all of them are exact in fewer bits.
    std::array::from_fn(|_| f64::from(number(rng)) * if rng.below(2) == 0 { 1.0 } else { 1.1 })
}

/// Any numbers, or how something in a game is placed.
fn matrix(rng: &mut Rng) -> Matrix {
    if rng.below(3) == 0 {
        // A row of zeros now and then, so that there is no inverse.
        let zeros = rng.below(40);
        return Matrix(std::array::from_fn(|row| {
            if row == zeros { [0.0; 4] } else { numbers(rng) }
        }));
    }
    let scale = if rng.below(2) == 0 {
        1.0
    } else {
        rng.signed() + 1.5
    };
    let angles = wide(rng);
    Matrix::entity([0; 3].map(|_| rng.signed() * 4096.0), angles, scale)
}

/// The bits, so that signs of zeros count. All values that aren't numbers are the
/// same.
fn bits(values: &[f32]) -> Vec<u32> {
    let one = |x: &f32| if x.is_nan() { f32::NAN } else { *x }.to_bits();
    values.iter().map(one).collect()
}

/// Calls both functions with the same arguments. They change a copy each of the
/// numbers that are named first.
macro_rules! same {
    ($out:ident; $($c:ident $rust:ident($($arg:expr),*);)*) => {$({
        let before = $out;
        let expected = {
            let mut $out = before;
            // SAFETY: all pointers are to values of the right size.
            let result = unsafe { $c($($arg),*) };
            (result, $out)
        };
        let result = {
            let mut $out = before;
            // SAFETY: as above.
            let result = unsafe { $rust($($arg),*) };
            (result, $out)
        };
        assert_eq!(result.0, expected.0, stringify!($rust));
        assert_eq!(
            bits(result.1.as_flattened()),
            bits(expected.1.as_flattened()),
            "{} of {before:?}", stringify!($rust)
        );
    })*};
}

fn at(rows: &mut [[f32; 4]; 4]) -> *mut Matrix {
    std::ptr::from_mut(rows).cast()
}

#[test]
fn matrices_from_numbers_match() {
    // SAFETY: a constant.
    assert_eq!(identitymatrix, unsafe { c_identitymatrix });
    let mut rng = Rng(33);
    for _ in 0..CASES {
        let mut out: [[f32; 4]; 4] = matrix(&mut rng).0;
        let [x, y, z, w, angle, scale, factor] = wide(&mut rng);
        let [pitch, yaw, roll] = wide(&mut rng);
        let vectors: [Vec3; 4] = std::array::from_fn(|_| numbers(&mut rng));
        let [a, b, c, d] = &vectors;
        let rows: [[f32; 4]; 3] = std::array::from_fn(|_| numbers(&mut rng));
        let doubles: [[f64; 4]; 4] = std::array::from_fn(|_| wide(&mut rng));
        // Rotations have a length of about 1.
        let length = (x * x + y * y + z * z + w * w).sqrt();
        let [qx, qy, qz, qw] = [x, y, z, w].map(|x| x / length);
        let pose = std::array::from_fn(|_| rng.bits() as i16);
        let small = number(&mut rng);
        same! { out;
            c_Matrix4x4_Clear Matrix4x4_Clear(at(&mut out));
            c_Matrix4x4_CreateIdentity Matrix4x4_CreateIdentity(at(&mut out));
            c_Matrix4x4_CreateTranslate Matrix4x4_CreateTranslate(at(&mut out), x, y, z);
            c_Matrix4x4_CreateRotate Matrix4x4_CreateRotate(at(&mut out), angle, x, y, z);
            c_Matrix4x4_CreateScale Matrix4x4_CreateScale(at(&mut out), x);
            c_Matrix4x4_CreateScale3 Matrix4x4_CreateScale3(at(&mut out), x, y, z);
            c_Matrix4x4_CreateFromQuakeEntity Matrix4x4_CreateFromQuakeEntity(at(&mut out), x, y, z, pitch, yaw, roll, scale);
            c_Matrix4x4_FromVectors Matrix4x4_FromVectors(at(&mut out), a, b, c, d);
            c_Matrix4x4_FromArrayDoubleD3D Matrix4x4_FromArrayDoubleD3D(at(&mut out), &doubles);
            c_Matrix4x4_FromArray12FloatGL Matrix4x4_FromArray12FloatGL(at(&mut out), &vectors);
            c_Matrix4x4_FromArray12FloatD3D Matrix4x4_FromArray12FloatD3D(at(&mut out), &rows);
            c_Matrix4x4_FromOriginQuat Matrix4x4_FromOriginQuat(at(&mut out), angle, scale, factor, qx, qy, qz, qw);
            c_Matrix4x4_FromDoom3Joint Matrix4x4_FromDoom3Joint(at(&mut out), angle, scale, factor, qx, qy, qz);
            c_Matrix4x4_FromBonePose7s Matrix4x4_FromBonePose7s(at(&mut out), small, &pose);
            c_Matrix4x4_Reflect Matrix4x4_Reflect(at(&mut out), qx, qy, qz, angle, factor);
            c_Matrix4x4_ConcatTranslate Matrix4x4_ConcatTranslate(at(&mut out), x, y, z);
            c_Matrix4x4_ConcatRotate Matrix4x4_ConcatRotate(at(&mut out), angle, x, y, z);
            c_Matrix4x4_ConcatScale Matrix4x4_ConcatScale(at(&mut out), x);
            c_Matrix4x4_ConcatScale3 Matrix4x4_ConcatScale3(at(&mut out), x, y, z);
            c_Matrix4x4_SetOrigin Matrix4x4_SetOrigin(at(&mut out), x, y, z);
            c_Matrix4x4_AdjustOrigin Matrix4x4_AdjustOrigin(at(&mut out), x, y, z);
            c_Matrix4x4_Scale Matrix4x4_Scale(at(&mut out), scale, factor);
            c_Matrix4x4_Abs Matrix4x4_Abs(at(&mut out));
        }
        out = [[0.0; 4]; 4];
        assert_eq!(out[0][0], 0.0);
    }
}

#[test]
fn operations_match() {
    let mut rng = Rng(34);
    let mut singular = 0;
    for _ in 0..CASES {
        let mut out: [[f32; 4]; 4] = matrix(&mut rng).0;
        let (a, b) = (matrix(&mut rng), matrix(&mut rng));
        let part = f64::from(number(&mut rng));
        let max = [0.0, 30.0, 45.0, 80.0][rng.below(4)];
        let point = numbers(&mut rng);
        let four = numbers(&mut rng);
        let [x, y, z, d] = four;
        // SAFETY: both are matrices.
        singular += u32::from(unsafe { Matrix4x4_Invert_Full(at(&mut out), &a) } == 0);
        same! { out;
            c_Matrix4x4_Copy Matrix4x4_Copy(at(&mut out), &a);
            c_Matrix4x4_Concat Matrix4x4_Concat(at(&mut out), &a, &b);
            c_Matrix4x4_Invert_Full Matrix4x4_Invert_Full(at(&mut out), &a);
            c_Matrix4x4_Invert_Simple Matrix4x4_Invert_Simple(at(&mut out), &a);
            c_Matrix4x4_Interpolate Matrix4x4_Interpolate(at(&mut out), &a, &b, part);
            c_Matrix4x4_Accumulate Matrix4x4_Accumulate(at(&mut out), &a, part);
            c_Matrix4x4_Normalize Matrix4x4_Normalize(at(&mut out), &a);
            c_Matrix4x4_Normalize3 Matrix4x4_Normalize3(at(&mut out), &a);
            c_Matrix4x4_QuakeToDuke3D Matrix4x4_QuakeToDuke3D(&a, at(&mut out), max);
            c_Matrix4x4_ToArrayFloatGL Matrix4x4_ToArrayFloatGL(&a, at(&mut out));
            c_Matrix4x4_FromArrayFloatGL Matrix4x4_FromArrayFloatGL(at(&mut out), &a);
            c_Matrix4x4_FromArrayFloatD3D Matrix4x4_FromArrayFloatD3D(at(&mut out), &a);
            c_Matrix4x4_ToArray12FloatGL Matrix4x4_ToArray12FloatGL(&a, at(&mut out).cast());
            c_Matrix4x4_ToArray12FloatD3D Matrix4x4_ToArray12FloatD3D(&a, at(&mut out).cast());
            c_Matrix4x4_Transform Matrix4x4_Transform(&a, &point, at(&mut out).cast());
            c_Matrix4x4_Transform4 Matrix4x4_Transform4(&a, &four, at(&mut out).cast());
            c_Matrix4x4_Transform3x3 Matrix4x4_Transform3x3(&a, &point, at(&mut out).cast());
            c_Matrix4x4_TransformPositivePlane Matrix4x4_TransformPositivePlane(&a, x, y, z, d, at(&mut out).cast());
            c_Matrix4x4_TransformStandardPlane Matrix4x4_TransformStandardPlane(&a, x, y, z, d, at(&mut out).cast());
            c_Matrix4x4_OriginFromMatrix Matrix4x4_OriginFromMatrix(&a, at(&mut out).cast());
            // The callers do these three in place.
            c_Matrix4x4_Normalize3 Matrix4x4_Normalize3(at(&mut out), at(&mut out));
            c_Matrix4x4_Interpolate Matrix4x4_Interpolate(at(&mut out), &a, at(&mut out), part);
            c_Matrix4x4_QuakeToDuke3D Matrix4x4_QuakeToDuke3D(at(&mut out), at(&mut out), max);
        }
        let mut axes = [[0.0; 3]; 4];
        same! { axes;
            c_Matrix4x4_ToVectors Matrix4x4_ToVectors(&a, &raw mut axes[0], &raw mut axes[1], &raw mut axes[2], &raw mut axes[3]);
        }
        axes = [[0.0; 3]; 4];
        assert_eq!(axes[0][0], 0.0);
        // SAFETY: a matrix.
        let [c, rust] = unsafe {
            [
                c_Matrix4x4_ScaleFromMatrix(&a),
                Matrix4x4_ScaleFromMatrix(&a),
            ]
        };
        assert_eq!(c.to_bits(), rust.to_bits());
    }
    assert!(singular > 1_000, "{singular}");
}

#[test]
fn bone_poses_match() {
    let mut rng = Rng(35);
    let mut kinds = [0; 4];
    for _ in 0..CASES {
        let m = matrix(&mut rng);
        let scale = number(&mut rng);
        let [mut c, mut rust] = [[7; 7]; 2];
        // SAFETY: a matrix, and poses.
        unsafe {
            c_Matrix4x4_ToBonePose7s(&m, scale, &mut c);
            Matrix4x4_ToBonePose7s(&m, scale, &mut rust);
        }
        assert_eq!(rust, c, "{m:?} {scale}");
        let largest = (3..7).max_by_key(|&i| c[i].unsigned_abs()).unwrap();
        kinds[largest - 3] += 1;
    }
    assert!(kinds.iter().all(|&count| count > 5_000), "{kinds:?}");
}
