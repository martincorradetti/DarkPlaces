//! Replaces `collision.c`; declared in `collision.h`.
//!
//! What a trace runs into is found by the model's own functions, which then call back
//! for each brush or triangle. Those are C, and may abandon the frame with `longjmp`.
//! So nothing here owns memory while it calls them.

// The signatures are the C ones.
#![allow(clippy::too_many_arguments)]

use core::cell::UnsafeCell;
use core::ffi::{c_int, c_void};
use core::ptr::{self, NonNull};
use std::ffi::CString;

use dp_collision::brush::{
    self, BoxShape, Brush, Face, Sides, TriangleBrush, boxes_touch, triangle_overlaps,
};
use dp_collision::cache::{Found, Key, TraceCache};
use dp_collision::compile::compile;
use dp_collision::sweep::{self, Contact, Moving};
use dp_collision::trace::Extended;
use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;

use crate::engine::{self, Con_DPrint, Con_Print, OwnSetting, Setting};
use crate::model::{Model, Texture};
use crate::raw;

/// A texture, or none.
pub type Surface = Option<NonNull<Texture>>;
/// `trace_t`
pub type Trace = dp_collision::trace::Trace<Surface, Option<NonNull<c_void>>>;

/// `colbrushf_t`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs, reason = "see collision.h")]
pub struct ColBrush {
    pub mins: Vec3,
    pub maxs: Vec3,
    pub markframe: c_int,
    pub supercontents: c_int,
    pub numplanes: c_int,
    pub planes: *mut Face<Surface>,
    pub numedgedirs: c_int,
    pub edgedirs: *mut Vec3,
    pub numpoints: c_int,
    pub points: *mut Vec3,
    pub numtriangles: c_int,
    pub elements: *mut c_int,
    pub texture: Surface,
    pub q3surfaceflags: c_int,
    pub isaabb: c_int,
    pub hasaabbplanes: c_int,
}

/// `colboxbrushf_t`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs, reason = "see collision.h")]
pub struct ColBoxBrush {
    pub shape: BoxShape<Surface>,
    pub brush: ColBrush,
}

impl ColBrush {
    /// # Safety
    ///
    /// The arrays must be readable for as many elements as `counts` says, which is
    /// this brush or another, and not be written to while the result is in use.
    unsafe fn view<'a>(&self, counts: &Self) -> Brush<'a, Surface> {
        // SAFETY: the caller guarantees the arrays.
        unsafe {
            Brush {
                points: raw::slice(self.points, raw::length(counts.numpoints)),
                edges: raw::slice(self.edgedirs, raw::length(counts.numedgedirs)),
                faces: raw::slice(self.planes, raw::length(counts.numplanes)),
                is_box: self.isaabb != 0,
                has_box_faces: self.hasaabbplanes != 0,
                texture: self.texture,
                surface_flags: self.q3surfaceflags,
            }
        }
    }

    /// Only what a point can collide with. `Collision_ClipTrace_Box` leaves the edges
    /// and the texture of its brush uninitialized, so they can't be read here.
    ///
    /// # Safety
    ///
    /// As for [`view`](Self::view), but only for the faces and corners.
    unsafe fn view_for_points<'a>(this: *const Self, counts: *const Self) -> Brush<'a, Surface> {
        // SAFETY: the caller guarantees this.
        unsafe {
            Brush {
                points: raw::slice((*this).points, raw::length((*counts).numpoints)),
                edges: &[],
                faces: raw::slice((*this).planes, raw::length((*counts).numplanes)),
                is_box: (*this).isaabb != 0,
                has_box_faces: (*this).hasaabbplanes != 0,
                texture: None,
                surface_flags: 0,
            }
        }
    }
}

/// # Safety
///
/// Both must be complete brushes that nothing writes to while the result is in use.
/// The one at the end must have room for as many corners, edges and faces as the one
/// at the start. A small box far away can become a point there, which has none.
unsafe fn moving<'a>(start: *const ColBrush, end: *const ColBrush) -> Moving<'a, Surface> {
    // SAFETY: the caller guarantees this.
    unsafe {
        Moving {
            start: (*start).view(&*start),
            end: (*end).view(&*start),
        }
    }
}

const BOTH: u32 = Setting::CLIENT | Setting::SERVER;

/// How far from a surface things stop.
#[unsafe(no_mangle)]
pub static collision_impactnudge: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_impactnudge",
    c"0.03125",
    c"how much to back off from the impact",
);
/// How much longer to make movements.
#[unsafe(no_mangle)]
pub static collision_extendmovelength: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_extendmovelength",
    c"16",
    c"internal bias on trace length to ensure detection of collisions within the collision_impactnudge distance so that short moves do not degrade across frames (this does not alter the final trace length)",
);
/// The same for boxes that game code traces.
#[unsafe(no_mangle)]
pub static collision_extendtraceboxlength: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_extendtraceboxlength",
    c"1",
    c"internal bias for tracebox() qc builtin to account for collision_impactnudge (this does not alter the final trace length)",
);
/// The same for lines that game code traces.
#[unsafe(no_mangle)]
pub static collision_extendtracelinelength: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_extendtracelinelength",
    c"1",
    c"internal bias for traceline() qc builtin to account for collision_impactnudge (this does not alter the final trace length)",
);
/// Whether to use the code for boxes for lines, too.
#[unsafe(no_mangle)]
pub static collision_debug_tracelineasbox: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_debug_tracelineasbox",
    c"0",
    c"workaround for any bugs in Collision_TraceLineBrushFloat by using Collision_TraceBrushBrushFloat",
);
/// Whether to use the cache.
#[unsafe(no_mangle)]
pub static collision_cache: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_cache",
    c"1",
    c"store results of collision traces for next frame to reuse if possible (optimization)",
);
/// See [`Sides::Sloped`].
#[unsafe(no_mangle)]
pub static collision_triangle_bevelsides: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_triangle_bevelsides",
    c"0",
    c"generate sloped edge planes on triangles - if 0, see axialedgeplanes",
);
/// See [`Sides::Axial`].
#[unsafe(no_mangle)]
pub static collision_triangle_axialsides: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_triangle_axialsides",
    c"1",
    c"generate axially-aligned edge planes on triangles - otherwise use perpendicular edge planes",
);
/// Whether to look at all parts of a map.
#[unsafe(no_mangle)]
pub static collision_bih_fullrecursion: OwnSetting = OwnSetting::new(
    BOTH,
    c"collision_bih_fullrecursion",
    c"0",
    c"debugging option to disable the bih recursion optimizations by iterating the entire tree",
);

/// Registers the settings and prepares the cache.
#[unsafe(no_mangle)]
pub extern "C" fn Collision_Init() {
    for setting in [
        &collision_impactnudge,
        &collision_extendmovelength,
        &collision_extendtracelinelength,
        &collision_extendtraceboxlength,
        &collision_debug_tracelineasbox,
        &collision_cache,
        &collision_triangle_bevelsides,
        &collision_triangle_axialsides,
        &collision_bih_fullrecursion,
    ] {
        setting.register();
    }
    Collision_Cache_Reset(true);
}

/// Prints with one of the functions of the engine.
fn print(function: unsafe extern "C" fn(*const core::ffi::c_char), text: String) {
    if let Ok(text) = CString::new(text) {
        // SAFETY: a terminated string.
        unsafe { function(text.as_ptr()) };
    }
}

/// The bits for the material of a texture.
///
/// # Safety
///
/// The texture must be one of a model that is loaded.
unsafe fn material(texture: Surface) -> c_int {
    // SAFETY: the caller guarantees this.
    texture.map_or(0, |texture| unsafe { (*texture.as_ptr()).material })
}

/// Adds a contact, if there is one.
///
/// # Safety
///
/// Its textures must be of models that are loaded.
#[inline]
unsafe fn record(trace: &mut Trace, contact: Option<Contact<Surface>>, supercontents: c_int) {
    if let Some(contact) = contact {
        // SAFETY: the caller guarantees the textures.
        trace.record(contact, supercontents, |texture| unsafe {
            material(texture)
        });
    }
}

/// Makes a brush from the planes around it, in one piece of memory from `mempool`.
/// Null if that doesn't work.
///
/// # Safety
///
/// `mempool` must be a memory pool of the engine, and `originalplanes` readable for
/// `numoriginalplanes` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_NewBrushFromPlanes(
    mempool: *mut c_void,
    numoriginalplanes: c_int,
    originalplanes: *const Face<Surface>,
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
    hasaabbplanes: c_int,
) -> *mut ColBrush {
    // SAFETY: the caller guarantees the planes.
    let faces = unsafe { raw::slice(originalplanes, raw::length(numoriginalplanes)) };
    let Some(compiled) = compile(faces, |note| print(Con_DPrint, note)) else {
        return ptr::null_mut();
    };

    let (points, edges) = (&compiled.points, &compiled.edges);
    let numbers = compiled.triangles.as_flattened();
    let size = size_of::<ColBrush>()
        + size_of_val(faces)
        + size_of_val(&points[..])
        + size_of_val(&edges[..])
        + size_of_val(numbers);
    // SAFETY: the caller guarantees the pool. The parts are in the same order as
    // their sizes above. Each has at most the alignment of the one before it.
    let brush = unsafe {
        let brush: *mut ColBrush = engine::allocate(mempool, size, c"collision.rs", line!()).cast();
        let planes: *mut Face<Surface> = brush.add(1).cast();
        planes.copy_from_nonoverlapping(faces.as_ptr(), faces.len());
        let corners: *mut Vec3 = planes.add(faces.len()).cast();
        corners.copy_from_nonoverlapping(points.as_ptr(), points.len());
        let edgedirs = corners.add(points.len());
        edgedirs.copy_from_nonoverlapping(edges.as_ptr(), edges.len());
        // They overwrite the edges, as in the original (KNOWN_BUGS.md, 12). Fixing it
        // would change how things collide.
        let elements: *mut c_int = edgedirs.cast();
        elements.copy_from_nonoverlapping(numbers.as_ptr(), numbers.len());
        brush.write(ColBrush {
            mins: compiled.mins,
            maxs: compiled.maxs,
            markframe: 0,
            supercontents,
            numplanes: faces.len() as c_int,
            planes,
            numedgedirs: edges.len() as c_int,
            edgedirs,
            numpoints: points.len() as c_int,
            points: corners,
            numtriangles: compiled.triangles.len() as c_int,
            elements,
            texture,
            q3surfaceflags,
            isaabb: compiled.is_box.into(),
            hasaabbplanes,
        });
        brush
    };
    // SAFETY: it has just been made.
    let view = unsafe { (*brush).view(&*brush) };
    for problem in view.problems() {
        print(Con_Print, problem);
    }
    brush
}

/// Makes a brush for a box or a point.
///
/// # Safety
///
/// `boxbrush` must be writable, and `mins` and `maxs` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_BrushForBox(
    boxbrush: *mut ColBoxBrush,
    mins: *const Vec3,
    maxs: *const Vec3,
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
) {
    // SAFETY: the caller guarantees this. The pointers are to parts of the same
    // structure.
    unsafe {
        let (mins, maxs) = (*mins, *maxs);
        (&raw mut (*boxbrush).shape).write(BoxShape::new(mins, maxs, texture, q3surfaceflags));
        let (numpoints, numedgedirs, numplanes) = if BoxShape::<Surface>::is_point(mins, maxs) {
            (1, 0, 0)
        } else {
            (8, 3, 6)
        };
        (&raw mut (*boxbrush).brush).write(ColBrush {
            mins: mins.map(|x| x - 1.0),
            maxs: maxs.map(|x| x + 1.0),
            markframe: 0,
            supercontents,
            numplanes,
            planes: (&raw mut (*boxbrush).shape.faces).cast(),
            numedgedirs,
            edgedirs: (&raw mut (*boxbrush).shape.edges).cast(),
            numpoints,
            points: (&raw mut (*boxbrush).shape.points).cast(),
            numtriangles: 0,
            elements: ptr::null_mut(),
            texture,
            q3surfaceflags,
            isaabb: 1,
            hasaabbplanes: 1,
        });
    }
}

/// Moves one brush towards another.
///
/// # Safety
///
/// `trace` must be readable and writable, and not in use elsewhere. The brushes must
/// be complete, with textures of models that are loaded, and each of those at the end
/// must have room for as many corners, edges and faces as the one at the start.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceBrushBrushFloat(
    trace: *mut Trace,
    trace_start: *const ColBrush,
    trace_end: *const ColBrush,
    other_start: *const ColBrush,
    other_end: *const ColBrush,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let trace = &mut *trace;
        let limits = trace.limits(collision_impactnudge.value());
        let contact = sweep::brush(
            &moving(trace_start, trace_end),
            &moving(other_start, other_end),
            limits,
        );
        record(trace, contact, (*other_start).supercontents);
    }
}

/// Moves a point towards a brush.
///
/// # Safety
///
/// As for [`Collision_TraceBrushBrushFloat`]. The points must be readable. The edges
/// and the texture of the brushes don't matter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceLineBrushFloat(
    trace: *mut Trace,
    linestart: *const Vec3,
    lineend: *const Vec3,
    other_start: *const ColBrush,
    other_end: *const ColBrush,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let trace = &mut *trace;
        let limits = trace.limits(collision_impactnudge.value());
        let (start, end) = (*linestart, *lineend);
        let other = Moving {
            start: ColBrush::view_for_points(other_start, other_start),
            end: ColBrush::view_for_points(other_end, other_start),
        };
        let contact = if collision_debug_tracelineasbox.integer() != 0 {
            let point = |shape| Brush {
                points: shape,
                edges: &[],
                faces: &[],
                is_box: true,
                has_box_faces: true,
                texture: None,
                surface_flags: 0,
            };
            let (start, end) = ([start], [end]);
            let moving = Moving {
                start: point(&start),
                end: point(&end),
            };
            sweep::brush(&moving, &other, limits)
        } else {
            sweep::point(start, end, other.start.faces, other.end.faces, limits)
        };
        record(trace, contact, (*other_start).supercontents);
    }
}

/// Finds out whether a point is in a brush.
///
/// # Safety
///
/// As for [`Collision_TraceLineBrushFloat`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TracePointBrushFloat(
    trace: *mut Trace,
    linestart: *const Vec3,
    other_start: *const ColBrush,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let faces = ColBrush::view_for_points(other_start, other_start).faces;
        let contact =
            sweep::inside(*linestart, faces).map(|exit| Contact::Inside { leaves: true, exit });
        record(&mut *trace, contact, (*other_start).supercontents);
    }
}

/// What all triangles of a mesh have in common.
struct TriangleKind {
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
}

impl TriangleKind {
    /// Moves a brush towards a triangle.
    ///
    /// # Safety
    ///
    /// Textures must be of models that are loaded.
    unsafe fn trace_brush(
        &self,
        trace: &mut Trace,
        moving: &Moving<Surface>,
        corners: [Vec3; 3],
        sides: Sides,
        nudge: f32,
    ) {
        let triangle = TriangleBrush::new(corners, sides, self.texture, self.q3surfaceflags);
        let other = triangle.brush();
        // SAFETY: always valid.
        if unsafe { engine::developer_extra.integer } != 0 && !other.faces.is_empty() {
            for problem in other.problems() {
                print(Con_Print, problem);
            }
            for i in other.wrong_faces() {
                let note = format!("Error in brush plane generation, plane {i}\n");
                print(Con_DPrint, note);
            }
        }
        let other = Moving {
            start: other,
            end: other,
        };
        let contact = sweep::brush(moving, &other, trace.limits(nudge));
        // SAFETY: the caller guarantees the textures.
        unsafe { record(trace, contact, self.supercontents) };
    }

    /// Moves a point towards a triangle.
    ///
    /// # Safety
    ///
    /// As above.
    #[inline]
    unsafe fn trace_line(
        &self,
        trace: &mut Trace,
        start: Vec3,
        end: Vec3,
        corners: [&Vec3; 3],
        nudge: f32,
    ) {
        let hit = sweep::triangle(start, end, corners, trace.limits(nudge));
        if let Some((fraction, plane)) = hit {
            // SAFETY: the caller guarantees the texture.
            if trace.stops_at(self.supercontents, || unsafe { material(self.texture) }) {
                trace.fraction = fraction.into();
                trace.hit(plane, self.supercontents, self.q3surfaceflags, self.texture);
            }
        }
    }
}

fn sides() -> Sides {
    if collision_triangle_bevelsides.integer() != 0 {
        Sides::Sloped
    } else if collision_triangle_axialsides.integer() != 0 {
        Sides::Axial
    } else {
        Sides::Perpendicular
    }
}

/// Moves a brush towards a triangle.
///
/// # Safety
///
/// As for [`Collision_TraceBrushBrushFloat`]. The corners must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceBrushTriangleFloat(
    trace: *mut Trace,
    thisbrush_start: *const ColBrush,
    thisbrush_end: *const ColBrush,
    v0: *const Vec3,
    v1: *const Vec3,
    v2: *const Vec3,
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
) {
    let kind = TriangleKind {
        supercontents,
        q3surfaceflags,
        texture,
    };
    // SAFETY: the caller guarantees this.
    unsafe {
        let moving = moving(thisbrush_start, thisbrush_end);
        let nudge = collision_impactnudge.value();
        kind.trace_brush(&mut *trace, &moving, [*v0, *v1, *v2], sides(), nudge);
    }
}

/// Moves a point towards a triangle. Only its front is solid.
///
/// # Safety
///
/// `trace` must be readable and writable, and not in use elsewhere. The points must be
/// readable, and `texture` null or of a model that is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceLineTriangleFloat(
    trace: *mut Trace,
    linestart: *const Vec3,
    lineend: *const Vec3,
    point0: *const Vec3,
    point1: *const Vec3,
    point2: *const Vec3,
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
) {
    let kind = TriangleKind {
        supercontents,
        q3surfaceflags,
        texture,
    };
    // SAFETY: the caller guarantees this.
    unsafe {
        let (start, end) = (*linestart, *lineend);
        let corners = [&*point0, &*point1, &*point2];
        let nudge = collision_impactnudge.value();
        kind.trace_line(&mut *trace, start, end, corners, nudge);
    }
}

/// Triangles as numbers of vertices, with optional boxes around each group of them.
struct TriangleMesh<'a> {
    triangles: &'a [[c_int; 3]],
    vertices: *const Vec3,
    boxes: *const [Vec3; 2],
    group: usize,
}

impl TriangleMesh<'_> {
    /// Calls `visit` with the corners of each triangle whose group touches a box. A
    /// group size of 0 means that there are no groups.
    ///
    /// # Safety
    ///
    /// All vertices must be readable, and so must the box of each group.
    #[inline(always)]
    unsafe fn near(&self, area: (Vec3, Vec3), mut visit: impl FnMut([&Vec3; 3])) {
        let has_groups = self.group > 0;
        let size = if has_groups {
            self.group
        } else {
            self.triangles.len().max(1)
        };
        for (i, group) in self.triangles.chunks(size).enumerate() {
            if has_groups {
                // SAFETY: the caller guarantees a box for each group.
                let [mins, maxs] = unsafe { *self.boxes.add(i) };
                if !boxes_touch((mins, maxs), area) {
                    continue;
                }
            }
            for triangle in group {
                // SAFETY: the caller guarantees the vertices.
                visit(triangle.map(|i| unsafe { &*self.vertices.offset(i as isize) }));
            }
        }
    }
}

/// Moves a brush towards the triangles of a mesh. If `stride` is positive, there is a
/// box in `bbox6f` for each group of that many triangles. If it is 0, each triangle is
/// compared with the box around the movement first.
///
/// # Safety
///
/// As for [`Collision_TraceBrushBrushFloat`]. The mesh must be complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceBrushTriangleMeshFloat(
    trace: *mut Trace,
    thisbrush_start: *const ColBrush,
    thisbrush_end: *const ColBrush,
    numtriangles: c_int,
    element3i: *const [c_int; 3],
    vertex3f: *const Vec3,
    stride: c_int,
    bbox6f: *const [Vec3; 2],
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
    segmentmins: *const Vec3,
    segmentmaxs: *const Vec3,
) {
    let kind = TriangleKind {
        supercontents,
        q3surfaceflags,
        texture,
    };
    // SAFETY: the caller guarantees this.
    unsafe {
        let trace = &mut *trace;
        let moving = moving(thisbrush_start, thisbrush_end);
        let mesh = TriangleMesh {
            triangles: raw::slice(element3i, raw::length(numtriangles)),
            vertices: vertex3f,
            boxes: bbox6f,
            group: raw::length(stride),
        };
        let area = (*segmentmins, *segmentmaxs);
        let (sides, nudge) = (sides(), collision_impactnudge.value());
        mesh.near(area, |corners| {
            let corners = corners.map(|corner| *corner);
            if stride != 0 || triangle_overlaps(corners, area) {
                kind.trace_brush(trace, &moving, corners, sides, nudge);
            }
        });
    }
}

/// Moves a point towards the triangles of a mesh. If `stride` is positive, there is a
/// box in `bbox6f` for each group of that many triangles.
///
/// # Safety
///
/// As for [`Collision_TraceLineTriangleFloat`]. The mesh must be complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_TraceLineTriangleMeshFloat(
    trace: *mut Trace,
    linestart: *const Vec3,
    lineend: *const Vec3,
    numtriangles: c_int,
    element3i: *const [c_int; 3],
    vertex3f: *const Vec3,
    stride: c_int,
    bbox6f: *const [Vec3; 2],
    supercontents: c_int,
    q3surfaceflags: c_int,
    texture: Surface,
    segmentmins: *const Vec3,
    segmentmaxs: *const Vec3,
) {
    let kind = TriangleKind {
        supercontents,
        q3surfaceflags,
        texture,
    };
    // SAFETY: the caller guarantees this.
    unsafe {
        let trace = &mut *trace;
        let mesh = TriangleMesh {
            triangles: raw::slice(element3i, raw::length(numtriangles)),
            vertices: vertex3f,
            boxes: bbox6f,
            group: raw::length(stride),
        };
        let (start, end) = (*linestart, *lineend);
        let area = if mesh.group == 0 {
            ([0.0; 3], [0.0; 3])
        } else {
            (*segmentmins, *segmentmaxs)
        };
        let nudge = collision_impactnudge.value();
        mesh.near(area, |corners| {
            kind.trace_line(trace, start, end, corners, nudge);
        });
    }
}

/// What the result of a trace against something visible depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CacheKey {
    model: *mut Model,
    end: Vec3,
    start: Vec3,
    solid: c_int,
    skipped: c_int,
    skipped_materials: c_int,
    matrix: Matrix,
}

impl Key for CacheKey {
    fn hash(&self) -> u32 {
        // Each number times its place, where the pointer comes first.
        let sum = |words: &[u32], first: usize| {
            words
                .iter()
                .zip(first as u32..)
                .fold(0_u32, |sum, (word, place)| {
                    sum.wrapping_add(word.wrapping_mul(place))
                })
        };
        let after_model = size_of::<*mut Model>() / 4 + 1;
        // The upper part of a pointer that has none is 0.
        let model = self.model as usize as u64;
        let numbers = [self.solid, self.skipped, self.skipped_materials].map(|x| x as u32);
        let rows = self.matrix.0.map(|row| row.map(f32::to_bits));
        sum(&[model as u32, (model >> 32) as u32], 1)
            .wrapping_add(sum(&self.end.map(f32::to_bits), after_model))
            .wrapping_add(sum(&self.start.map(f32::to_bits), after_model + 3))
            .wrapping_add(sum(&numbers, after_model + 6))
            .wrapping_add(sum(rows.as_flattened(), after_model + 9))
    }
}

struct Cache(UnsafeCell<TraceCache<CacheKey, Trace>>);

// SAFETY: only the main thread uses these functions, see collision.h.
unsafe impl Sync for Cache {}

static CACHE: Cache = Cache(UnsafeCell::new(TraceCache::new()));

impl Cache {
    /// Runs something with the cache, which must not call any function of the engine.
    fn with<R>(&self, f: impl FnOnce(&mut TraceCache<CacheKey, Trace>) -> R) -> R {
        // SAFETY: only one thread uses it, and `f` can't get here again.
        f(unsafe { &mut *self.0.get() })
    }
}

/// Forgets all traces, for example because the map changed. `resetlimits` also gives
/// back the memory that was needed for many of them.
#[unsafe(no_mangle)]
pub extern "C" fn Collision_Cache_Reset(resetlimits: bool) {
    CACHE.with(|cache| {
        let size = if !resetlimits && cache.size() > 0 {
            cache.size()
        } else if collision_cache.integer() != 0 {
            TraceCache::<CacheKey, Trace>::INITIAL_SIZE
        } else {
            1
        };
        cache.reset(size);
    });
}

/// Starts a new frame.
#[unsafe(no_mangle)]
pub extern "C" fn Collision_Cache_NewFrame() {
    let size = CACHE.with(|cache| cache.size());
    let wrong_size = if collision_cache.integer() != 0 {
        size < TraceCache::<CacheKey, Trace>::INITIAL_SIZE
    } else {
        size > 1
    };
    if wrong_size {
        Collision_Cache_Reset(true);
    }
    CACHE.with(TraceCache::next_frame);
}

/// Looks for a trace in the cache, or does it.
///
/// # Safety
///
/// `trace` must be writable. `run` must do the trace, and write the result there.
unsafe fn cached(trace: *mut Trace, key: &CacheKey, run: impl FnOnce()) {
    if collision_cache.integer() == 0 {
        engine::count(engine::Statistic::TracesDone);
        return run();
    }
    let missing = CACHE.with(|cache| match cache.look_up(key) {
        Found::Known(place) => {
            if let Some(result) = cache.result(place) {
                // SAFETY: the caller guarantees that it is writable.
                unsafe { trace.write(*result) };
            }
            None
        }
        Found::Missing(place) => Some(place),
    });
    match missing {
        None => engine::count(engine::Statistic::TracesKnown),
        Some(place) => {
            engine::count(engine::Statistic::TracesDone);
            run();
            // SAFETY: `run` has written it.
            let result = unsafe { trace.read() };
            CACHE.with(|cache| cache.store(place, result));
        }
    }
}

/// Traces a line against the visible surfaces of a model, unless that has been done.
///
/// # Safety
///
/// Only the main thread may call it. As for [`Collision_ClipLineToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_Cache_ClipLineToGenericEntitySurfaces(
    trace: *mut Trace,
    model: *mut Model,
    matrix: *const Matrix,
    inversematrix: *const Matrix,
    start: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let key = CacheKey {
            model,
            end: *end,
            start: *start,
            solid: hitsupercontentsmask,
            skipped: skipsupercontentsmask,
            skipped_materials: skipmaterialflagsmask,
            matrix: *matrix,
        };
        cached(trace, &key, || {
            Collision_ClipLineToGenericEntity(
                trace,
                model,
                ptr::null(),
                ptr::null(),
                &ORIGIN,
                &ORIGIN,
                0,
                matrix,
                inversematrix,
                start,
                end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
                collision_extendmovelength.value(),
                true,
            );
        });
    }
}

/// Traces a line against the visible surfaces of the world, unless that has been done.
///
/// # Safety
///
/// Only the main thread may call it. As for [`Collision_ClipLineToWorld`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_Cache_ClipLineToWorldSurfaces(
    trace: *mut Trace,
    model: *mut Model,
    start: *const Vec3,
    end: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let key = CacheKey {
            model,
            end: *end,
            start: *start,
            solid: hitsupercontentsmask,
            skipped: skipsupercontentsmask,
            skipped_materials: skipmaterialflagsmask,
            matrix: Matrix::IDENTITY,
        };
        cached(trace, &key, || {
            Collision_ClipLineToWorld(
                trace,
                model,
                start,
                end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
                collision_extendmovelength.value(),
                true,
            );
        });
    }
}

const ORIGIN: Vec3 = [0.0; 3];

unsafe extern "C" {
    /// Traces a box against another one, in `model_brush.c`.
    fn Collision_ClipTrace_Box(
        trace: *mut Trace,
        cmins: *const Vec3,
        cmaxs: *const Vec3,
        start: *const Vec3,
        mins: *const Vec3,
        maxs: *const Vec3,
        end: *const Vec3,
        hitsupercontentsmask: c_int,
        skipsupercontentsmask: c_int,
        skipmaterialflagsmask: c_int,
        boxsupercontents: c_int,
        boxq3surfaceflags: c_int,
        boxtexture: Surface,
    );
    /// Finds out whether a point is in a box.
    fn Collision_ClipTrace_Point(
        trace: *mut Trace,
        cmins: *const Vec3,
        cmaxs: *const Vec3,
        start: *const Vec3,
        hitsupercontentsmask: c_int,
        skipsupercontentsmask: c_int,
        skipmaterialflagsmask: c_int,
        boxsupercontents: c_int,
        boxq3surfaceflags: c_int,
        boxtexture: Surface,
    );
}

/// Turns the surface that was hit back from the directions of a model.
///
/// # Safety
///
/// Both must be readable, and `trace` writable.
unsafe fn turn_back(trace: *mut Trace, matrix: *const Matrix) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let plane = &mut (*trace).plane;
        let [x, y, z, dist] = (*matrix).positive_plane(plane.normal, plane.dist);
        plane.normal = [x, y, z];
        plane.dist = dist;
    }
}

/// Traces a box against a model, or against the box from `bodymins` to `bodymaxs` if it
/// has none. `matrix` is where the model is, and `inversematrix` the opposite.
///
/// # Safety
///
/// `trace` must be writable. `model` must be null or completely loaded, `frameblend` and
/// `skeleton` must be what its functions expect. The rest must be readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipToGenericEntity(
    trace: *mut Trace,
    model: *mut Model,
    frameblend: *const c_void,
    skeleton: *const c_void,
    bodymins: *const Vec3,
    bodymaxs: *const Vec3,
    bodysupercontents: c_int,
    matrix: *const Matrix,
    inversematrix: *const Matrix,
    tstart: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    tend: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let way = Extended::new(*tstart, *tend, extend);
        trace.write(Trace::new());
        let inverse = &*inversematrix;
        let (start, end) = (inverse.point(way.start), inverse.point(way.end));

        if let Some(trace_box) = model.as_ref().and_then(|model| model.trace_box) {
            let [x, y, z, _] = inverse.0;
            let is_rotated = [x[1], x[2], y[0], y[2], z[0], z[1]]
                .iter()
                .any(|x| *x != 0.0);
            match (*model).trace_brush {
                Some(trace_brush) if is_rotated => {
                    // The box isn't along the axes of the model, so build a brush.
                    let mut at_start = rotated_box(*mins, *maxs, way.start, inverse);
                    let mut at_end = rotated_box(*mins, *maxs, way.end, inverse);
                    let at_start = at_start.connect();
                    let at_end = at_end.connect();
                    trace_brush(
                        model,
                        frameblend,
                        skeleton,
                        trace.cast(),
                        at_start.cast(),
                        at_end.cast(),
                        hitsupercontentsmask,
                        skipsupercontentsmask,
                        skipmaterialflagsmask,
                    );
                }
                _ => trace_box(
                    model,
                    frameblend,
                    skeleton,
                    trace.cast(),
                    &start,
                    mins,
                    maxs,
                    &end,
                    hitsupercontentsmask,
                    skipsupercontentsmask,
                    skipmaterialflagsmask,
                ),
            }
        } else {
            Collision_ClipTrace_Box(
                trace,
                bodymins,
                bodymaxs,
                &start,
                mins,
                maxs,
                &end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
                bodysupercontents,
                0,
                None,
            );
        }
        way.finish(&mut *trace);
        turn_back(trace, matrix);
    }
}

/// A box after moving it by `offset` and transforming it. It isn't connected yet.
fn rotated_box(mins: Vec3, maxs: Vec3, offset: Vec3, matrix: &Matrix) -> ColBoxBrush {
    let mut shape = BoxShape::new(mins, maxs, None, 0);
    let (points, edges, faces) = if BoxShape::<Surface>::is_point(mins, maxs) {
        (1, 0, 0)
    } else {
        (8, 3, 6)
    };
    let (used_points, used_faces) = (&mut shape.points[..points], &mut shape.faces[..faces]);
    brush::translate(offset, used_points, used_faces);
    let used_edges = &mut shape.edges[..edges];
    let (mins, maxs) = brush::transform(matrix, used_points, used_edges, used_faces);
    ColBoxBrush {
        shape,
        brush: ColBrush {
            mins,
            maxs,
            markframe: 0,
            supercontents: 0,
            numplanes: faces as c_int,
            planes: ptr::null_mut(),
            numedgedirs: edges as c_int,
            edgedirs: ptr::null_mut(),
            numpoints: points as c_int,
            points: ptr::null_mut(),
            numtriangles: 0,
            elements: ptr::null_mut(),
            texture: None,
            q3surfaceflags: 0,
            isaabb: 0,
            hasaabbplanes: 0,
        },
    }
}

impl ColBoxBrush {
    /// Points the brush to its own shape, after which it must not move.
    fn connect(&mut self) -> *mut ColBrush {
        let this: *mut Self = self;
        // SAFETY: parts of the same structure.
        unsafe {
            (*this).brush.points = (&raw mut (*this).shape.points).cast();
            (*this).brush.edgedirs = (&raw mut (*this).shape.edges).cast();
            (*this).brush.planes = (&raw mut (*this).shape.faces).cast();
            &raw mut (*this).brush
        }
    }
}

/// Traces a box against the world. Without a model, nothing is hit.
///
/// # Safety
///
/// As for [`Collision_ClipToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipToWorld(
    trace: *mut Trace,
    model: *mut Model,
    tstart: *const Vec3,
    mins: *const Vec3,
    maxs: *const Vec3,
    tend: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let way = Extended::new(*tstart, *tend, extend);
        trace.write(Trace::new());
        if let Some(trace_box) = model.as_ref().and_then(|model| model.trace_box) {
            trace_box(
                model,
                ptr::null(),
                ptr::null(),
                trace.cast(),
                &way.start,
                mins,
                maxs,
                &way.end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        }
        way.finish(&mut *trace);
    }
}

/// The function of a model that traces lines.
///
/// # Safety
///
/// `model` must be null or completely loaded.
unsafe fn line_function(model: *const Model, hitsurfaces: bool) -> Option<crate::model::TraceLine> {
    // SAFETY: the caller guarantees this.
    let model = unsafe { model.as_ref() }?;
    model
        .trace_visible
        .filter(|_| hitsurfaces)
        .or(model.trace_line)
}

/// Traces a line against a model, or against a box if it has none. `hitsurfaces` asks for
/// what is visible.
///
/// # Safety
///
/// As for [`Collision_ClipToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipLineToGenericEntity(
    trace: *mut Trace,
    model: *mut Model,
    frameblend: *const c_void,
    skeleton: *const c_void,
    bodymins: *const Vec3,
    bodymaxs: *const Vec3,
    bodysupercontents: c_int,
    matrix: *const Matrix,
    inversematrix: *const Matrix,
    tstart: *const Vec3,
    tend: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
    hitsurfaces: bool,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let way = Extended::new(*tstart, *tend, extend);
        trace.write(Trace::new());
        let start = (*inversematrix).point(way.start);
        let end = (*inversematrix).point(way.end);
        if let Some(trace_line) = line_function(model, hitsurfaces) {
            trace_line(
                model,
                frameblend,
                skeleton,
                trace.cast(),
                &start,
                &end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        } else {
            Collision_ClipTrace_Box(
                trace,
                bodymins,
                bodymaxs,
                &start,
                &ORIGIN,
                &ORIGIN,
                &end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
                bodysupercontents,
                0,
                None,
            );
        }
        way.finish(&mut *trace);
        turn_back(trace, matrix);
    }
}

/// Traces a line against the world. Without a model, nothing is hit.
///
/// # Safety
///
/// As for [`Collision_ClipToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipLineToWorld(
    trace: *mut Trace,
    model: *mut Model,
    tstart: *const Vec3,
    tend: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
    extend: f32,
    hitsurfaces: bool,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let way = Extended::new(*tstart, *tend, extend);
        trace.write(Trace::new());
        if let Some(trace_line) = line_function(model, hitsurfaces) {
            trace_line(
                model,
                ptr::null(),
                ptr::null(),
                trace.cast(),
                &way.start,
                &way.end,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        }
        way.finish(&mut *trace);
    }
}

/// Finds out what is at a point of a model, or in a box if it has none. The model's
/// frame isn't passed on, as in the original.
///
/// # Safety
///
/// As for [`Collision_ClipToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipPointToGenericEntity(
    trace: *mut Trace,
    model: *mut Model,
    _frameblend: *const c_void,
    _skeleton: *const c_void,
    bodymins: *const Vec3,
    bodymaxs: *const Vec3,
    bodysupercontents: c_int,
    matrix: *const Matrix,
    inversematrix: *const Matrix,
    start: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let position = *start;
        trace.write(Trace::new());
        let transformed = (*inversematrix).point(position);
        if let Some(trace_point) = model.as_ref().and_then(|model| model.trace_point) {
            trace_point(
                model,
                ptr::null(),
                ptr::null(),
                trace.cast(),
                &transformed,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        } else {
            Collision_ClipTrace_Point(
                trace,
                bodymins,
                bodymaxs,
                &transformed,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
                bodysupercontents,
                0,
                None,
            );
        }
        (*trace).end = position.map(f64::from);
        turn_back(trace, matrix);
    }
}

/// Finds out what is at a point of the world.
///
/// # Safety
///
/// As for [`Collision_ClipToGenericEntity`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_ClipPointToWorld(
    trace: *mut Trace,
    model: *mut Model,
    start: *const Vec3,
    hitsupercontentsmask: c_int,
    skipsupercontentsmask: c_int,
    skipmaterialflagsmask: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let position = *start;
        trace.write(Trace::new());
        if let Some(trace_point) = model.as_ref().and_then(|model| model.trace_point) {
            trace_point(
                model,
                ptr::null(),
                ptr::null(),
                trace.cast(),
                &position,
                hitsupercontentsmask,
                skipsupercontentsmask,
                skipmaterialflagsmask,
            );
        }
        (*trace).end = position.map(f64::from);
    }
}

/// Adds what the trace against `touch` found to the result for everything.
///
/// # Safety
///
/// Both traces must be readable, and `cliptrace` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Collision_CombineTraces(
    cliptrace: *mut Trace,
    trace: *const Trace,
    touch: *mut c_void,
    isbmodel: bool,
) {
    // SAFETY: the caller guarantees this. The copy allows both to be the same.
    unsafe {
        let trace = *trace;
        (*cliptrace).combine(&trace, NonNull::new(touch), isbmodel);
    }
}
