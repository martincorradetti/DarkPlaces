//! Replaces `polygon.c`; declared in `polygon.h`.
//!
//! The counts these functions report can exceed the given maximum. In that case
//! only the points that fit are written, as in the original.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::ffi::c_int;

use dp_geometry::polygon::{Plane, Scalar, Vec3, clip, split};

use crate::raw;

/// A C array of points that ignores writes past its end.
///
/// It keeps a pointer rather than a slice, because the array may be
/// uninitialized and a caller may state a larger maximum than it has room for,
/// knowing that few points will be written.
struct Output<T> {
    points: *mut Vec3<T>,
    max: usize,
}

impl<T: Scalar> Output<T> {
    /// # Safety
    ///
    /// Until the last call to `write`, `points` must be writable at every index
    /// that is less than `max` and gets written.
    unsafe fn new(points: *mut T, max: c_int) -> Self {
        Self {
            points: points.cast(),
            max: raw::length(max),
        }
    }

    fn write(&self, index: usize, point: Vec3<T>) {
        if index < self.max {
            // SAFETY: `new` requires room for this point. An array of three
            // has the same alignment as its element.
            unsafe { self.points.add(index).write(point) };
        }
    }
}

fn count(points: usize) -> c_int {
    // At most two points come out per point that went in.
    points as c_int
}

/// Writes the four corners of a large square on a plane.
///
/// # Safety
///
/// `outpoints` must be writable for 12 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonF_QuadForPlane(
    outpoints: *mut f32,
    planenormalx: f32,
    planenormaly: f32,
    planenormalz: f32,
    planedist: f32,
    quadsize: f32,
) {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees room for four points.
    unsafe {
        outpoints
            .cast::<[Vec3<f32>; 4]>()
            .write(plane.quad(quadsize))
    };
}

/// Clips a polygon to the front of a plane and returns the number of points.
///
/// # Safety
///
/// `inpoints` must be readable for `innumpoints` points, `outfrontpoints`
/// writable for `outfrontmaxpoints` points, and the two must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonF_Clip(
    innumpoints: c_int,
    inpoints: *const f32,
    planenormalx: f32,
    planenormaly: f32,
    planenormalz: f32,
    planedist: f32,
    epsilon: f32,
    outfrontmaxpoints: c_int,
    outfrontpoints: *mut f32,
) -> c_int {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees both buffers.
    let (points, front) = unsafe {
        (
            raw::slice(inpoints.cast(), raw::length(innumpoints)),
            Output::new(outfrontpoints, outfrontmaxpoints),
        )
    };
    count(clip(points, &plane, epsilon, |i, p| front.write(i, p)))
}

/// Splits a polygon by a plane. Every count pointer may be null.
///
/// # Safety
///
/// `inpoints` must be readable for `innumpoints` points, each output writable
/// for its maximum, and no output may overlap the input. The count pointers must
/// be null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonF_Divide(
    innumpoints: c_int,
    inpoints: *const f32,
    planenormalx: f32,
    planenormaly: f32,
    planenormalz: f32,
    planedist: f32,
    epsilon: f32,
    outfrontmaxpoints: c_int,
    outfrontpoints: *mut f32,
    neededfrontpoints: *mut c_int,
    outbackmaxpoints: c_int,
    outbackpoints: *mut f32,
    neededbackpoints: *mut c_int,
    oncountpointer: *mut c_int,
) {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees all three buffers.
    let (points, front, back) = unsafe {
        (
            raw::slice(inpoints.cast(), raw::length(innumpoints)),
            Output::new(outfrontpoints, outfrontmaxpoints),
            Output::new(outbackpoints, outbackmaxpoints),
        )
    };
    let counts = split(
        points,
        &plane,
        epsilon,
        |i, p| front.write(i, p),
        |i, p| back.write(i, p),
    );
    for (pointer, value) in [
        (neededfrontpoints, counts.front),
        (neededbackpoints, counts.back),
        (oncountpointer, counts.on),
    ] {
        if !pointer.is_null() {
            // SAFETY: not null, so the caller guarantees it is writable.
            unsafe { pointer.write(count(value)) };
        }
    }
}

/// Writes the four corners of a large square on a plane.
///
/// # Safety
///
/// `outpoints` must be writable for 12 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonD_QuadForPlane(
    outpoints: *mut f64,
    planenormalx: f64,
    planenormaly: f64,
    planenormalz: f64,
    planedist: f64,
    quadsize: f64,
) {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees room for four points.
    unsafe {
        outpoints
            .cast::<[Vec3<f64>; 4]>()
            .write(plane.quad(quadsize))
    };
}

/// Clips a polygon to the front of a plane and returns the number of points.
///
/// # Safety
///
/// `inpoints` must be readable for `innumpoints` points, `outfrontpoints`
/// writable for `outfrontmaxpoints` points, and the two must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonD_Clip(
    innumpoints: c_int,
    inpoints: *const f64,
    planenormalx: f64,
    planenormaly: f64,
    planenormalz: f64,
    planedist: f64,
    epsilon: f64,
    outfrontmaxpoints: c_int,
    outfrontpoints: *mut f64,
) -> c_int {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees both buffers.
    let (points, front) = unsafe {
        (
            raw::slice(inpoints.cast(), raw::length(innumpoints)),
            Output::new(outfrontpoints, outfrontmaxpoints),
        )
    };
    count(clip(points, &plane, epsilon, |i, p| front.write(i, p)))
}

/// Splits a polygon by a plane. Every count pointer may be null.
///
/// # Safety
///
/// `inpoints` must be readable for `innumpoints` points, each output writable
/// for its maximum, and no output may overlap the input. The count pointers must
/// be null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PolygonD_Divide(
    innumpoints: c_int,
    inpoints: *const f64,
    planenormalx: f64,
    planenormaly: f64,
    planenormalz: f64,
    planedist: f64,
    epsilon: f64,
    outfrontmaxpoints: c_int,
    outfrontpoints: *mut f64,
    neededfrontpoints: *mut c_int,
    outbackmaxpoints: c_int,
    outbackpoints: *mut f64,
    neededbackpoints: *mut c_int,
    oncountpointer: *mut c_int,
) {
    let plane = Plane {
        normal: [planenormalx, planenormaly, planenormalz],
        dist: planedist,
    };
    // SAFETY: the caller guarantees all three buffers.
    let (points, front, back) = unsafe {
        (
            raw::slice(inpoints.cast(), raw::length(innumpoints)),
            Output::new(outfrontpoints, outfrontmaxpoints),
            Output::new(outbackpoints, outbackmaxpoints),
        )
    };
    let counts = split(
        points,
        &plane,
        epsilon,
        |i, p| front.write(i, p),
        |i, p| back.write(i, p),
    );
    for (pointer, value) in [
        (neededfrontpoints, counts.front),
        (neededbackpoints, counts.back),
        (oncountpointer, counts.on),
    ] {
        if !pointer.is_null() {
            // SAFETY: not null, so the caller guarantees it is writable.
            unsafe { pointer.write(count(value)) };
        }
    }
}
