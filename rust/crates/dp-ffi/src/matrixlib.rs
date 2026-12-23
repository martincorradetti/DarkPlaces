//! Replaces `matrixlib.c`; declared in `matrixlib.h`.
//!
//! Outputs may be the same matrix as an input: everything is read first.

use core::ffi::c_int;

use dp_math::matrix::{BonePose, Matrix, Vec4};
use dp_math::vector::Vec3;

/// The transform that changes nothing.
#[unsafe(no_mangle)]
pub static identitymatrix: Matrix = Matrix::IDENTITY;

/// Copies a matrix.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Copy(out: *mut Matrix, input: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = *input;
    }
}

/// The transform that applies `in2` first and then `in1`.
///
/// # Safety
///
/// `out` must be writable, and both inputs readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Concat(
    out: *mut Matrix,
    in1: *const Matrix,
    in2: *const Matrix,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*in1).concat(&*in2);
    }
}

/// The opposite of any transform. Returns 0 if there is none.
///
/// # Safety
///
/// `out` must be writable, and `in1` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Invert_Full(out: *mut Matrix, in1: *const Matrix) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (inverse, exists) = (*in1).inverse();
        *out = inverse;
        exists.into()
    }
}

/// The opposite of a transform that only moves, rotates and scales evenly.
///
/// # Safety
///
/// `out` must be writable, and `in1` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Invert_Simple(out: *mut Matrix, in1: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*in1).simple_inverse();
    }
}

/// Part of the way from one matrix to another.
///
/// # Safety
///
/// `out` must be writable, and both inputs readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Interpolate(
    out: *mut Matrix,
    in1: *const Matrix,
    in2: *const Matrix,
    frac: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*in1).interpolate(&*in2, frac);
    }
}

/// Makes all elements zero.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Clear(out: *mut Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix([[0.0; 4]; 4]);
    }
}

/// Adds a matrix that counts for more or less. `input` must be readable.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Accumulate(out: *mut Matrix, input: *const Matrix, weight: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).add_weighted(&*input, weight);
    }
}

/// Without its scale, if that is the same in all directions.
///
/// # Safety
///
/// `out` must be writable, and `in1` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Normalize(out: *mut Matrix, in1: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*in1).normalized();
    }
}

/// With axes of length 1.
///
/// # Safety
///
/// `out` must be writable, and `in1` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Normalize3(out: *mut Matrix, in1: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*in1).normalized_axes();
    }
}

/// Mirrors it at a plane, if `axisscale` is -2.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Reflect(
    out: *mut Matrix,
    normalx: f64,
    normaly: f64,
    normalz: f64,
    dist: f64,
    axisscale: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).reflected([normalx, normaly, normalz], dist, axisscale);
    }
}

/// Makes a transform that changes nothing.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_CreateIdentity(out: *mut Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::IDENTITY;
    }
}

/// Makes a transform that moves.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_CreateTranslate(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::translation([x, y, z]);
    }
}

/// Makes a transform that turns by an angle in degrees around an axis.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_CreateRotate(
    out: *mut Matrix,
    angle: f64,
    x: f64,
    y: f64,
    z: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::rotation(angle, [x, y, z]);
    }
}

/// Makes a transform that scales.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_CreateScale(out: *mut Matrix, x: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::scaling([x; 3]);
    }
}

/// Makes a transform that scales each axis.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_CreateScale3(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::scaling([x, y, z]);
    }
}

/// Makes the transform that places an entity.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments, reason = "the C interface has them")]
pub unsafe extern "C" fn Matrix4x4_CreateFromQuakeEntity(
    out: *mut Matrix,
    x: f64,
    y: f64,
    z: f64,
    pitch: f64,
    yaw: f64,
    roll: f64,
    scale: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::entity([x, y, z], [pitch, yaw, roll], scale);
    }
}

/// The same view, but looking up and down shears the picture.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_QuakeToDuke3D(
    input: *const Matrix,
    out: *mut Matrix,
    max_shear_angle: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).sheared(max_shear_angle);
    }
}

/// The directions of the axes and the origin.
///
/// # Safety
///
/// `input` must be readable, and the others writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ToVectors(
    input: *const Matrix,
    vx: *mut Vec3,
    vy: *mut Vec3,
    vz: *mut Vec3,
    t: *mut Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let m = *input;
        *vx = m.column(0);
        *vy = m.column(1);
        *vz = m.column(2);
        *t = m.column(3);
    }
}

/// The transform with these axes and this origin.
///
/// # Safety
///
/// `out` must be writable, and the others readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromVectors(
    out: *mut Matrix,
    vx: *const Vec3,
    vy: *const Vec3,
    vz: *const Vec3,
    t: *const Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::from_axes([*vx, *vy, *vz], *t);
    }
}

/// Reads a matrix of more precise numbers.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromArrayDoubleD3D(
    out: *mut Matrix,
    input: *const [[f64; 4]; 4],
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix((*input).map(|row| row.map(|x| x as f32)));
    }
}

/// Stores a matrix by columns.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ToArrayFloatGL(input: *const Matrix, out: *mut Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).transposed();
    }
}

/// Reads a matrix that is stored by columns.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromArrayFloatGL(out: *mut Matrix, input: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).transposed();
    }
}

/// Reads a matrix.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromArrayFloatD3D(out: *mut Matrix, input: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = *input;
    }
}

/// Stores the axes and the origin.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ToArray12FloatGL(input: *const Matrix, out: *mut [Vec3; 4]) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let m = *input;
        *out = [0, 1, 2, 3].map(|i| m.column(i));
    }
}

/// The transform with these axes and this origin.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromArray12FloatGL(out: *mut Matrix, input: *const [Vec3; 4]) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = {
            let [x, y, z, origin] = *input;
            Matrix::from_axes([x, y, z], origin)
        };
    }
}

/// Stores the first three rows.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ToArray12FloatD3D(input: *const Matrix, out: *mut [Vec4; 3]) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let [x, y, z, _] = (*input).0;
        *out = [x, y, z];
    }
}

/// The transform with these rows.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromArray12FloatD3D(out: *mut Matrix, input: *const [Vec4; 3]) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::from_rows(*input);
    }
}

/// The transform with this origin and rotation.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments, reason = "the C interface has them")]
pub unsafe extern "C" fn Matrix4x4_FromOriginQuat(
    out: *mut Matrix,
    ox: f64,
    oy: f64,
    oz: f64,
    x: f64,
    y: f64,
    z: f64,
    w: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::from_quaternion([ox, oy, oz], [x, y, z, w]);
    }
}

/// The same without the last number of the rotation, as in models of Doom 3.
///
/// # Safety
///
/// `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromDoom3Joint(
    out: *mut Matrix,
    ox: f64,
    oy: f64,
    oz: f64,
    x: f64,
    y: f64,
    z: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::from_short_quaternion([ox, oy, oz], [x, y, z]);
    }
}

/// Unpacks the pose of a bone.
///
/// # Safety
///
/// `out` must be writable, and `pose7s` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_FromBonePose7s(
    out: *mut Matrix,
    originscale: f32,
    pose7s: *const BonePose,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = Matrix::from_bone_pose(*pose7s, originscale);
    }
}

/// Packs the pose of a bone.
///
/// # Safety
///
/// `pose7s` must be writable, and `m` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ToBonePose7s(
    m: *const Matrix,
    origininvscale: f32,
    pose7s: *mut BonePose,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *pose7s = (*m).to_bone_pose(origininvscale);
    }
}

/// Transforms a point.
///
/// # Safety
///
/// `out` must be writable, and the others readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Transform(input: *const Matrix, v: *const Vec3, out: *mut Vec3) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).point(*v);
    }
}

/// Transforms four numbers.
///
/// # Safety
///
/// `out` must be writable, and the others readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Transform4(
    input: *const Matrix,
    v: *const Vec4,
    out: *mut Vec4,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).apply(*v);
    }
}

/// Transforms a direction.
///
/// # Safety
///
/// `out` must be writable, and the others readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Transform3x3(
    input: *const Matrix,
    v: *const Vec3,
    out: *mut Vec3,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).direction(*v);
    }
}

/// Transforms a plane, with the distance as a dot product.
///
/// # Safety
///
/// `o` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_TransformPositivePlane(
    input: *const Matrix,
    x: f32,
    y: f32,
    z: f32,
    d: f32,
    o: *mut Vec4,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *o = (*input).positive_plane([x, y, z], d);
    }
}

/// Transforms a plane, with a negative distance.
///
/// # Safety
///
/// `o` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_TransformStandardPlane(
    input: *const Matrix,
    x: f32,
    y: f32,
    z: f32,
    d: f32,
    o: *mut Vec4,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *o = (*input).standard_plane([x, y, z], d);
    }
}

/// Moves before the transform that was there.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ConcatTranslate(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).concat(&Matrix::translation([x, y, z]));
    }
}

/// Turns before the transform that was there.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ConcatRotate(
    out: *mut Matrix,
    angle: f64,
    x: f64,
    y: f64,
    z: f64,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).concat(&Matrix::rotation(angle, [x, y, z]));
    }
}

/// Scales before the transform that was there.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ConcatScale(out: *mut Matrix, x: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).concat(&Matrix::scaling([x; 3]));
    }
}

/// Scales each axis before the transform that was there.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ConcatScale3(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).concat(&Matrix::scaling([x, y, z]));
    }
}

/// The origin.
///
/// # Safety
///
/// `out` must be writable, and `input` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_OriginFromMatrix(input: *const Matrix, out: *mut Vec3) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*input).column(3);
    }
}

/// The factor by which distances grow.
///
/// # Safety
///
/// `input` must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_ScaleFromMatrix(input: *const Matrix) -> f64 {
    // SAFETY: the caller guarantees this.
    unsafe { (*input).scale() }
}

/// Changes the origin.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_SetOrigin(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*out).set_origin([x, y, z]);
    }
}

/// Moves the origin.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_AdjustOrigin(out: *mut Matrix, x: f64, y: f64, z: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*out).move_origin([x, y, z]);
    }
}

/// Scales the axes and the origin.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Scale(out: *mut Matrix, rotatescale: f64, originscale: f64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).scaled(rotatescale, originscale);
    }
}

/// With axes that only point in positive directions.
///
/// # Safety
///
/// `out` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Abs(out: *mut Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        *out = (*out).absolute_axes();
    }
}
