use std::ffi::{c_char, c_int, c_void};
use std::hint::black_box;
use std::mem::zeroed;
use std::ptr::{NonNull, null};

use dp_collision::brush::Face;
use dp_ffi::collision::*;
use dp_ffi::model::{Model, Texture};
use dp_geometry::polygon::Plane;
use dp_math::vector::{Vec3, normalize_once};
use dp_oracle::portals::oracle_model_size;
use dp_oracle::{Rng, collision::*};

use crate::Bench;

unsafe extern "C" {
    fn oracle_pool() -> *mut c_void;
    fn free(memory: *mut c_void);
    fn oracle_console(length: *mut usize) -> *const c_char;
}

/// A trace that hits nothing.
unsafe extern "C" fn nothing(
    _: *mut Model,
    _: *const c_void,
    _: *const c_void,
    _: *mut c_void,
    _: *const Vec3,
    _: *const Vec3,
    _: c_int,
    _: c_int,
    _: c_int,
) {
}

pub fn run(bench: &Bench) {
    let mut rng = Rng(71);
    // SAFETY: nothing else uses them.
    unsafe {
        c_Collision_Init();
        Collision_Init();
    }
    // SAFETY: all zeros are valid.
    let texture: Texture = unsafe { zeroed() };
    let texture = Some(NonNull::from(&texture));
    let mut random = |size: f64| -> Vec3 { [(); 3].map(|()| (rng.signed() * size) as f32) };

    // Brushes as in a map: a box and some slopes, with collision planes.
    let planes: Vec<Vec<Face<Surface>>> = (0..64)
        .map(|i| {
            let mut normals = [[0.0; 3]; 6];
            for (i, normal) in normals.iter_mut().enumerate() {
                normal[i / 2] = if i % 2 == 0 { 1.0 } else { -1.0 };
            }
            let mut normals = normals.to_vec();
            normals.extend((0..i % 4 * 2).map(|_| normalize_once(random(1.0))));
            normals
                .into_iter()
                .map(|normal| Face {
                    texture,
                    surface_flags: 0,
                    plane: Plane {
                        normal,
                        dist: 64.0 + random(32.0)[0],
                    },
                })
                .collect()
        })
        .collect();
    let make = |function: NewBrush, planes: &[Face<Surface>]| {
        // SAFETY: the planes are there, and the pool can be anything.
        unsafe {
            function(
                oracle_pool(),
                planes.len() as c_int,
                planes.as_ptr(),
                1,
                0,
                texture,
                1,
            )
        }
    };
    let brushes: Vec<*mut ColBrush> = planes
        .iter()
        .map(|planes| make(c_Collision_NewBrushFromPlanes, planes))
        .collect();

    // Movements near the brushes, some of which hit.
    let ends: Vec<[Vec3; 2]> = (0..64).map(|_| [random(200.0), random(100.0)]).collect();
    let boxes: Vec<[Box<ColBoxBrush>; 2]> = ends
        .iter()
        .map(|ends| {
            ends.map(|at| {
                // SAFETY: all zeros are valid, and there is room for the result.
                let mut out: Box<ColBoxBrush> = Box::new(unsafe { zeroed() });
                let (mins, maxs) = (at.map(|x| x - 16.0), at.map(|x| x + 16.0));
                // SAFETY: as above.
                unsafe { c_Collision_BrushForBox(&mut *out, &mins, &maxs, 0, 0, None) };
                out
            })
        })
        .collect();
    let triangles: Vec<[Vec3; 3]> = (0..64)
        .map(|_| {
            let centre = random(60.0);
            [(); 3].map(|()| {
                let offset = random(64.0);
                std::array::from_fn(|i| centre[i] + offset[i])
            })
        })
        .collect();
    let mut trace = Trace::new();
    trace.solid_contents = 1;

    let load = |function: NewBrush| {
        for planes in &planes {
            let brush = make(function, planes);
            // SAFETY: null, or allocated by the test's memory functions.
            unsafe { free(brush.cast()) };
        }
        // Planes that don't touch their brush cause messages.
        // SAFETY: there is room for the length.
        unsafe { oracle_console(&mut 0) };
    };
    bench.compare(
        "NewBrushFromPlanes, 64",
        &mut || load(c_Collision_NewBrushFromPlanes),
        &mut || load(Collision_NewBrushFromPlanes),
    );

    let boxes_against_brushes = |function: TraceBrush| {
        for [start, end] in &boxes {
            for &brush in &brushes {
                let mut trace = trace;
                // SAFETY: all brushes are complete.
                unsafe { function(&mut trace, &start.brush, &end.brush, brush, brush) };
                black_box(trace.fraction);
            }
        }
    };
    bench.compare(
        "TraceBrushBrush, box",
        &mut || boxes_against_brushes(c_Collision_TraceBrushBrushFloat),
        &mut || boxes_against_brushes(Collision_TraceBrushBrushFloat),
    );

    type TraceLine = unsafe extern "C" fn(
        *mut Trace,
        *const Vec3,
        *const Vec3,
        *const ColBrush,
        *const ColBrush,
    );
    let lines_against_brushes = |function: TraceLine| {
        for [start, end] in &ends {
            for &brush in &brushes {
                let mut trace = trace;
                // SAFETY: all brushes are complete.
                unsafe { function(&mut trace, start, end, brush, brush) };
                black_box(trace.fraction);
            }
        }
    };
    bench.compare(
        "TraceLineBrush",
        &mut || lines_against_brushes(c_Collision_TraceLineBrushFloat),
        &mut || lines_against_brushes(Collision_TraceLineBrushFloat),
    );

    type TracePoint = unsafe extern "C" fn(*mut Trace, *const Vec3, *const ColBrush);
    let points_in_brushes = |function: TracePoint| {
        for [_, point] in &ends {
            for &brush in &brushes {
                let mut trace = trace;
                // SAFETY: all brushes are complete.
                unsafe { function(&mut trace, point, brush) };
                black_box(trace.start_depth);
            }
        }
    };
    bench.compare(
        "TracePointBrush",
        &mut || points_in_brushes(c_Collision_TracePointBrushFloat),
        &mut || points_in_brushes(Collision_TracePointBrushFloat),
    );

    type BrushTriangle = unsafe extern "C" fn(
        *mut Trace,
        *const ColBrush,
        *const ColBrush,
        *const Vec3,
        *const Vec3,
        *const Vec3,
        c_int,
        c_int,
        Surface,
    );
    let boxes_against_triangles = |function: BrushTriangle| {
        for [start, end] in &boxes {
            for [a, b, c] in &triangles {
                let mut trace = trace;
                // SAFETY: everything is complete.
                unsafe {
                    function(&mut trace, &start.brush, &end.brush, a, b, c, 1, 0, texture);
                }
                black_box(trace.fraction);
            }
        }
    };
    bench.compare(
        "TraceBrushTriangle",
        &mut || boxes_against_triangles(c_Collision_TraceBrushTriangleFloat),
        &mut || boxes_against_triangles(Collision_TraceBrushTriangleFloat),
    );

    type LineTriangle = unsafe extern "C" fn(
        *mut Trace,
        *const Vec3,
        *const Vec3,
        *const Vec3,
        *const Vec3,
        *const Vec3,
        c_int,
        c_int,
        Surface,
    );
    let lines_against_triangles = |function: LineTriangle| {
        for [start, end] in &ends {
            for [a, b, c] in &triangles {
                let mut trace = trace;
                // SAFETY: everything is complete.
                unsafe { function(&mut trace, start, end, a, b, c, 1, 0, texture) };
                black_box(trace.fraction);
            }
        }
    };
    bench.compare(
        "TraceLineTriangle",
        &mut || lines_against_triangles(c_Collision_TraceLineTriangleFloat),
        &mut || lines_against_triangles(Collision_TraceLineTriangleFloat),
    );

    type Mesh = unsafe extern "C" fn(
        *mut Trace,
        *const Vec3,
        *const Vec3,
        c_int,
        *const [c_int; 3],
        *const Vec3,
        c_int,
        *const [Vec3; 2],
        c_int,
        c_int,
        Surface,
        *const Vec3,
        *const Vec3,
    );
    let elements: Vec<[c_int; 3]> = (0..64).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]).collect();
    let lines_against_mesh = |function: Mesh| {
        for [start, end] in &ends {
            let mut trace = trace;
            // SAFETY: the mesh is complete. Without groups, the rest isn't used.
            unsafe {
                function(
                    &mut trace,
                    start,
                    end,
                    elements.len() as c_int,
                    elements.as_ptr(),
                    triangles.as_ptr().cast(),
                    0,
                    null(),
                    1,
                    0,
                    texture,
                    null(),
                    null(),
                );
            }
            black_box(trace.fraction);
        }
    };
    bench.compare(
        "TraceLineTriangleMesh",
        &mut || lines_against_mesh(c_Collision_TraceLineTriangleMeshFloat),
        &mut || lines_against_mesh(Collision_TraceLineTriangleMeshFloat),
    );

    // What a trace costs besides the model's own function.
    // SAFETY: always valid.
    let mut model = vec![0_u64; unsafe { oracle_model_size() }.div_ceil(8)];
    let model = model.as_mut_ptr().cast::<Model>();
    // SAFETY: there is room for a model, for which all zeros are valid.
    unsafe {
        (*model).trace_line = Some(nothing);
        (*model).trace_visible = Some(nothing);
    }
    type World = unsafe extern "C" fn(
        *mut Trace,
        *mut Model,
        *const Vec3,
        *const Vec3,
        c_int,
        c_int,
        c_int,
        f32,
        bool,
    );
    let world = |function: World| {
        for [start, end] in &ends {
            let mut trace = trace;
            // SAFETY: the model is complete.
            unsafe { function(&mut trace, model, start, end, 1, 0, 0, 16.0, false) };
            black_box(trace.end);
        }
    };
    bench.compare(
        "ClipLineToWorld, 64",
        &mut || world(c_Collision_ClipLineToWorld),
        &mut || world(Collision_ClipLineToWorld),
    );

    type Cached =
        unsafe extern "C" fn(*mut Trace, *mut Model, *const Vec3, *const Vec3, c_int, c_int, c_int);
    let cached = |function: Cached| {
        for [start, end] in &ends {
            let mut trace = trace;
            // SAFETY: the model is complete.
            unsafe { function(&mut trace, model, start, end, 1, 0, 0) };
            black_box(trace.end);
        }
    };
    bench.compare(
        "Cache_ClipLineToWorld, 64",
        &mut || cached(c_Collision_Cache_ClipLineToWorldSurfaces),
        &mut || cached(Collision_Cache_ClipLineToWorldSurfaces),
    );
    for brush in brushes {
        // SAFETY: as above.
        unsafe { free(brush.cast()) };
    }
}

type NewBrush = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    *const Face<Surface>,
    c_int,
    c_int,
    Surface,
    c_int,
) -> *mut ColBrush;

type TraceBrush = unsafe extern "C" fn(
    *mut Trace,
    *const ColBrush,
    *const ColBrush,
    *const ColBrush,
    *const ColBrush,
);
