//! Traces lines and boxes to models in any pose.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull};

use dp_math::vector::Vec3;

use super::move_vertices;
use crate::collision::{
    ColBoxBrush, Collision_BrushForBox, Collision_TraceBrushTriangleMeshFloat,
    Collision_TraceLineTriangleMeshFloat, Trace,
};
use crate::model::{BLOCKS_VIEW, Model, TRANSLUCENT, TraceBox, TraceLine};
use crate::poses::{FrameBlend, Skeleton};
use crate::raw::{length, slice};

/// `SUPERCONTENTS_SOLID`
const SOLID: c_int = 1;

unsafe extern "C" {
    fn Mod_CollisionBIH_TraceLine(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        start: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
    fn Mod_CollisionBIH_TraceBox(
        model: *mut Model,
        frames: *const c_void,
        skeleton: *const c_void,
        trace: *mut c_void,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        solid: c_int,
        skipped: c_int,
        skipped_materials: c_int,
    );
}

/// What traces of models in any pose use.
pub(super) const TRACE_LINE: TraceLine = trace_line;
/// See [`TRACE_LINE`].
pub(super) const TRACE_BOX: TraceBox = trace_box;

/// Whether a model is in its first frame, for which there is a tree.
///
/// # Safety
///
/// Both must be null or as for [`trace_line`].
unsafe fn is_first_frame(frames: *const c_void, skeleton: *const c_void) -> bool {
    let (frames, skeleton) = (frames.cast::<FrameBlend>(), skeleton.cast::<Skeleton>());
    // SAFETY: the caller guarantees this.
    unsafe {
        let first = frames.is_null() || (*frames).frame == 0 && (*frames.add(1)).share == 0.0;
        first && (skeleton.is_null() || (*skeleton).transforms.is_null())
    }
}

/// Up to this many vertices need no memory of their own.
const FEW: usize = 1024;

/// Calls `trace` for each surface with the number of its triangles, these, all vertices, the contents
/// and the texture.
///
/// # Safety
///
/// As for [`trace_line`]. The pose must not be the first frame.
unsafe fn each_surface(
    model: *const Model,
    frames: *const c_void,
    skeleton: *const c_void,
    mut trace: impl FnMut(c_int, *const [c_int; 3], *const Vec3, c_int, crate::collision::Surface),
) {
    let mut few = MaybeUninit::<[Vec3; FEW]>::uninit();
    let mut many = Vec::new();
    // SAFETY: the caller guarantees this. There is room for all vertices, and the function of the
    // model stores all of them.
    unsafe {
        let mesh = &(*model).mesh;
        let count = length(mesh.vertex_count);
        let vertices: *mut Vec3 = if count > FEW {
            many.reserve_exact(count);
            many.as_mut_ptr()
        } else {
            few.as_mut_ptr().cast()
        };
        move_vertices(model, frames, skeleton, vertices);
        for surface in slice((*model).surfaces, length((*model).surface_count)) {
            let texture = NonNull::new(surface.texture.cast_mut());
            let is_translucent =
                texture.is_some_and(|texture| texture.as_ref().base_material & TRANSLUCENT != 0);
            let contents = if is_translucent {
                SOLID
            } else {
                SOLID | BLOCKS_VIEW
            };
            let elements = mesh.elements.add(length(surface.first_triangle));
            trace(
                surface.triangle_count,
                elements,
                vertices,
                contents,
                texture,
            );
        }
    }
}

/// The box around a movement, a bit larger.
fn area(start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3) -> (Vec3, Vec3) {
    let lower = |a: f32, b: f32| if a < b { a } else { b };
    let higher = |a: f32, b: f32| if a > b { a } else { b };
    (
        core::array::from_fn(|i| lower(start[i], end[i]) + mins[i] - 1.0),
        core::array::from_fn(|i| higher(start[i], end[i]) + maxs[i] + 1.0),
    )
}

/// Prepares the result of a trace.
///
/// # Safety
///
/// `trace` must be writable.
unsafe fn clear(trace: *mut Trace, [solid, skipped, skipped_materials]: [c_int; 3]) {
    // SAFETY: the caller guarantees this. All of this can be zero.
    unsafe {
        trace.write_bytes(0, 1);
        (*trace).fraction = 1.0;
        (*trace).solid_contents = solid;
        (*trace).skipped_contents = skipped;
        (*trace).skipped_materials = skipped_materials;
    }
}

/// Traces a line to a model.
///
/// # Safety
///
/// The model must be completely loaded. `frames` must be null or have 8 elements. `skeleton` must be
/// null, or its transforms must be null or as many as its model has bones. `trace` must be writable,
/// and the points readable.
unsafe extern "C" fn trace_line(
    model: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skipped: c_int,
    skipped_materials: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if is_first_frame(frames, skeleton) {
            return Mod_CollisionBIH_TraceLine(
                model,
                frames,
                skeleton,
                trace,
                start,
                end,
                solid,
                skipped,
                skipped_materials,
            );
        }
        let trace: *mut Trace = trace.cast();
        clear(trace, [solid, skipped, skipped_materials]);
        // Subtracting 0 changes nothing.
        let (mins, maxs) = area(*start, *end, [0.0; 3], [0.0; 3]);
        each_surface(
            model,
            frames,
            skeleton,
            |count, elements, vertices, contents, texture| {
                Collision_TraceLineTriangleMeshFloat(
                    trace,
                    start,
                    end,
                    count,
                    elements,
                    vertices,
                    0,
                    ptr::null(),
                    contents,
                    0,
                    texture,
                    &mins,
                    &maxs,
                );
            },
        );
    }
}

/// Traces a box to a model.
///
/// # Safety
///
/// As for [`trace_line`].
unsafe extern "C" fn trace_box(
    model: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skipped: c_int,
    skipped_materials: c_int,
) {
    let add = |a: Vec3, b: Vec3| -> Vec3 { core::array::from_fn(|i| a[i] + b[i]) };
    // SAFETY: the caller guarantees this.
    unsafe {
        let (mins_value, maxs_value) = (*mins, *maxs);
        if mins_value == maxs_value {
            let (from, to) = (add(*start, mins_value), add(*end, mins_value));
            trace_line(
                model,
                frames,
                skeleton,
                trace,
                &from,
                &to,
                solid,
                skipped,
                skipped_materials,
            );
            let trace = &mut *trace.cast::<Trace>();
            for (x, min) in trace.end.iter_mut().zip(mins_value) {
                *x -= f64::from(min);
            }
            return;
        }
        if is_first_frame(frames, skeleton) {
            return Mod_CollisionBIH_TraceBox(
                model,
                frames,
                skeleton,
                trace,
                start,
                mins,
                maxs,
                end,
                solid,
                skipped,
                skipped_materials,
            );
        }
        let trace: *mut Trace = trace.cast();
        clear(trace, [solid, skipped, skipped_materials]);
        let (area_mins, area_maxs) = area(*start, *end, mins_value, maxs_value);
        let mut brushes = [const { MaybeUninit::<ColBoxBrush>::uninit() }; 2];
        for (brush, place) in brushes.iter_mut().zip([*start, *end]) {
            let (low, high) = (add(place, mins_value), add(place, maxs_value));
            Collision_BrushForBox(brush.as_mut_ptr(), &low, &high, 0, 0, None);
        }
        let [from, to] = brushes
            .each_ref()
            .map(|brush| &raw const (*brush.as_ptr()).brush);
        each_surface(
            model,
            frames,
            skeleton,
            |count, elements, vertices, contents, texture| {
                Collision_TraceBrushTriangleMeshFloat(
                    trace,
                    from,
                    to,
                    count,
                    elements,
                    vertices,
                    0,
                    ptr::null(),
                    contents,
                    0,
                    texture,
                    &area_mins,
                    &area_maxs,
                );
            },
        );
    }
}
