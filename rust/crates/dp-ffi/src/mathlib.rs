//! Replaces `mathlib.c`; declared in `mathlib.h`.
//!
//! Most of `mathlib.h` is macros, which stay in C.

use core::ffi::{CStr, c_char, c_int, c_uint};

use dp_math::angles::{self, Axes};
use dp_math::normals::NORMALS;
use dp_math::plane::Plane;
use dp_math::random::Lehmer;
use dp_math::vector::{self, Transform, Vec3};

use crate::{engine, raw};

/// The zero vector.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static vec3_origin: Vec3 = [0.0; 3];

/// `1 / n` for every index `n`, and 0 for 0.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static ixtable: [f32; 4096] = vector::reciprocals();

/// The directions that alias models use for their normals.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static m_bytenormals: [Vec3; 162] = NORMALS;

/// Called when the engine starts. The C version fills `ixtable` here.
#[unsafe(no_mangle)]
pub extern "C" fn Mathlib_Init() {}

/// Writes a vector, unless the caller doesn't want it.
///
/// # Safety
///
/// `out` must be null or writable.
unsafe fn store(out: *mut Vec3, value: Vec3) {
    if !out.is_null() {
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { out.write(value) };
    }
}

/// The directions for some view angles. Outputs may be null.
///
/// # Safety
///
/// `angles` must be readable, and each output null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AngleVectors(
    angles: *const Vec3,
    forward: *mut Vec3,
    right: *mut Vec3,
    up: *mut Vec3,
) {
    // SAFETY: the caller guarantees all of them.
    unsafe {
        if right.is_null() && up.is_null() {
            return store(forward, Axes::forward(*angles));
        }
        let axes = Axes::new(*angles);
        store(forward, axes.forward);
        store(right, axes.right);
        store(up, axes.up);
    }
}

/// Like [`AngleVectors`], but with the direction to the left.
///
/// # Safety
///
/// As for [`AngleVectors`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AngleVectorsFLU(
    angles: *const Vec3,
    forward: *mut Vec3,
    left: *mut Vec3,
    up: *mut Vec3,
) {
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let axes = Axes::new(*angles);
        store(forward, axes.forward);
        store(left, axes.left);
        store(up, axes.up);
    }
}

/// Like [`AngleVectorsFLU`], but looks up and down by shearing the picture, up to
/// a pitch of `max_shear_angle`.
///
/// # Safety
///
/// As for [`AngleVectors`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AngleVectorsDuke3DFLU(
    angles: *const Vec3,
    forward: *mut Vec3,
    left: *mut Vec3,
    up: *mut Vec3,
    max_shear_angle: f64,
) {
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let axes = Axes::sheared(*angles, max_shear_angle);
        store(forward, axes.forward);
        store(left, axes.left);
        store(up, axes.up);
    }
}

/// The view angles for a forward and an up direction. `up` may be null.
///
/// # Safety
///
/// `angles` must be writable, `forward` readable, and `up` null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AnglesFromVectors(
    angles: *mut Vec3,
    forward: *const Vec3,
    up: *const Vec3,
    flippitch: bool,
) {
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let up = up.as_ref().copied();
        angles.write(angles::from_directions(*forward, up, flippitch));
    }
}

/// The right and the up direction for a forward direction without roll.
///
/// # Safety
///
/// `forward` must be readable, `right` and `up` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VectorVectors(forward: *const Vec3, right: *mut Vec3, up: *mut Vec3) {
    // SAFETY: the caller guarantees all of them.
    unsafe {
        let axes = vector::right_and_up(*forward);
        right.write(axes.0);
        up.write(axes.1);
    }
}

/// Changes a vector to length 1, unless it is zero. Returns the old length.
///
/// # Safety
///
/// `v` must be readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VectorNormalizeLength(v: *mut Vec3) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (normal, length) = vector::normalize(*v);
        v.write(normal);
        length
    }
}

/// The smallest power of two that isn't less than `value`, or 0 if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn CeilPowerOf2(value: c_uint) -> c_uint {
    value.checked_next_power_of_two().unwrap_or(0)
}

/// Prepares a plane for [`BoxOnPlaneSide`].
///
/// # Safety
///
/// `p` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PlaneClassify(p: *mut Plane) {
    // SAFETY: the caller guarantees this.
    unsafe { (*p).classify() };
}

/// Which sides of a plane a box touches: 1 is the front, 2 the back.
///
/// # Safety
///
/// All three must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BoxOnPlaneSide(
    emins: *const Vec3,
    emaxs: *const Vec3,
    p: *const Plane,
) -> c_int {
    // SAFETY: the caller guarantees all of them.
    unsafe { (*p).box_sides(*emins, *emaxs) }
}

/// The smallest box around some points. There has to be at least one: the first
/// is read even if `numpoints` is 0.
///
/// # Safety
///
/// `mins` and `maxs` must be writable, and `point3f` readable for `numpoints`
/// points and at least one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BoxFromPoints(
    mins: *mut Vec3,
    maxs: *mut Vec3,
    numpoints: c_int,
    point3f: *const Vec3,
) {
    // SAFETY: the caller guarantees all of them. The borrow of the points ends
    // before the box is written.
    unsafe {
        let others = raw::slice(point3f.wrapping_add(1), raw::length(numpoints - 1));
        let bounds = vector::bounds(*point3f, others);
        mins.write(bounds.0);
        maxs.write(bounds.1);
    }
}

/// Combines two transforms: `in2` is applied first.
///
/// # Safety
///
/// `in1` and `in2` must be readable and `out` writable. They may overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_ConcatTransforms(
    in1: *const Transform,
    in2: *const Transform,
    out: *mut Transform,
) {
    // SAFETY: the caller guarantees all of them.
    unsafe { out.write(vector::concat(&*in1, &*in2)) };
}

/// Prints a matrix on the console.
///
/// # Safety
///
/// `in_` must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Matrix4x4_Print(in_: *const [[f32; 4]; 4]) {
    // SAFETY: the caller guarantees this.
    for row in unsafe { *in_ } {
        let [x, y, z, w] = row.map(f64::from);
        // SAFETY: the format takes four doubles.
        unsafe { engine::Con_Printf(c"%f %f %f %f\n".as_ptr(), x, y, z, w) };
    }
}

/// Reads a vector such as `'1 2 3'`. Returns the number of the element where
/// reading stopped.
///
/// # Safety
///
/// `s` must be a terminated string and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Math_atov(s: *const c_char, out: *mut Vec3) -> c_int {
    // SAFETY: the caller guarantees both. The offsets are inside the string, so
    // what follows them is terminated too.
    unsafe {
        let text = CStr::from_ptr(s).to_bytes();
        let (value, stopped) = vector::parse(text, |at| engine::atof(s.add(at)) as f32);
        out.write(value);
        stopped as c_int
    }
}

/// The frame of a looping animation at the time `t`, in frames.
#[unsafe(no_mangle)]
pub extern "C" fn LoopingFrameNumberFromDouble(t: f64, loopframes: c_int) -> c_int {
    let count = f64::from(loopframes);
    if loopframes == 0 {
        t as c_int
    } else {
        // Not `rem_euclid`, which rounds differently.
        (t - (t / count).floor() * count) as c_int
    }
}

/// The state of a random number generator, most significant word first
/// (`randomseed_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RandomSeed {
    s: [u32; 4],
}

impl RandomSeed {
    /// Draws a number and keeps the new state.
    fn draw<T>(&mut self, number: impl Fn(&mut Lehmer) -> T) -> T {
        let state = self
            .s
            .iter()
            .fold(0, |state, &word| state << 32 | u128::from(word));
        let mut generator = Lehmer::new(state);
        let result = number(&mut generator);
        let state = generator.state();
        self.s = [96, 64, 32, 0].map(|shift| (state >> shift) as u32);
        result
    }
}

/// Starts a random sequence.
///
/// # Safety
///
/// `r` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Math_RandomSeed_FromInts(
    r: *mut RandomSeed,
    s0: c_uint,
    s1: c_uint,
    s2: c_uint,
    s3: c_uint,
) {
    // The generator needs an odd state.
    let seed = RandomSeed {
        s: [s0, s1, s2, s3 | 1],
    };
    // SAFETY: the caller guarantees this.
    unsafe { r.write(seed) };
}

/// The next number from 0 to 1.
///
/// # Safety
///
/// `r` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Math_randomf(r: *mut RandomSeed) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { (*r).draw(Lehmer::unit) }
}

/// The next number from -1 to 1.
///
/// # Safety
///
/// `r` must be readable and writable, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Math_crandomf(r: *mut RandomSeed) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { (*r).draw(Lehmer::signed) }
}
