use std::ffi::{c_int, c_void};
use std::hint::black_box;
use std::ptr::null;

use dp_ffi::collision::{Collision_Init, Trace};
use dp_ffi::model::Model;
use dp_ffi::model_brush_trace::*;
use dp_math::vector::Vec3;
use dp_oracle::collision::c_Collision_Init;
use dp_oracle::model_brush_trace::*;
use dp_oracle::solids::{Options, Solids};
use dp_oracle::{Rng, collision::oracle_set_checks};

use crate::Bench;

type TracePoint = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
type TraceLine = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
type TraceBox = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);

pub fn run(bench: &Bench) {
    let mut rng = Rng(91);
    // SAFETY: nothing else uses them.
    unsafe {
        c_Collision_Init();
        Collision_Init();
        oracle_set_checks(0);
        oracle_trace_settings(1, 1);
    }
    // As many things as in a map.
    let mut solids = Solids::new(
        &mut rng,
        &Options {
            size: 3000.0,
            brushes: 4000,
            triangles: [1500, 8000],
            odd: false,
        },
    );
    let model = solids.model();
    let mut ways = |length: f64| -> Vec<[Vec3; 2]> {
        (0..64)
            .map(|_| {
                let start = [(); 3].map(|()| rng.signed() * 3000.0);
                let end = start.map(|x| (x + rng.signed() * length) as f32);
                [start.map(|x| x as f32), end]
            })
            .collect()
    };
    let (near, far) = (ways(30.0), ways(2000.0));

    let points = |function: TracePoint| {
        for [start, _] in &near {
            let mut trace = Trace::new();
            // SAFETY: the model is complete.
            unsafe { function(model, null(), null(), &mut trace, start, 1, 0, 0) };
            black_box(trace.start_contents);
        }
    };
    bench.compare(
        "BIH TracePoint, 64",
        &mut || points(c_Mod_CollisionBIH_TracePoint),
        &mut || points(Mod_CollisionBIH_TracePoint),
    );

    let lines = |function: TraceLine, ways: &[[Vec3; 2]]| {
        for [start, end] in ways {
            let mut trace = Trace::new();
            // SAFETY: the model is complete.
            unsafe { function(model, null(), null(), &mut trace, start, end, 1, 0, 0) };
            black_box(trace.fraction);
        }
    };
    let boxes = |function: TraceBox, ways: &[[Vec3; 2]]| {
        let (mins, maxs) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 45.0]);
        for [start, end] in ways {
            let mut trace = Trace::new();
            // SAFETY: the model is complete.
            unsafe {
                function(
                    model,
                    null(),
                    null(),
                    &mut trace,
                    start,
                    &mins,
                    &maxs,
                    end,
                    1,
                    0,
                    0,
                );
            }
            black_box(trace.fraction);
        }
    };
    for (name, ways) in [("short", &near), ("long", &far)] {
        bench.compare(
            &format!("BIH TraceLine, 64 {name}"),
            &mut || lines(c_Mod_CollisionBIH_TraceLine, ways),
            &mut || lines(Mod_CollisionBIH_TraceLine, ways),
        );
        bench.compare(
            &format!("BIH TraceLineAgainstSurf., 64 {name}"),
            &mut || lines(c_Mod_CollisionBIH_TraceLineAgainstSurfaces, ways),
            &mut || lines(Mod_CollisionBIH_TraceLineAgainstSurfaces, ways),
        );
        bench.compare(
            &format!("BIH TraceBox, 64 {name}"),
            &mut || boxes(c_Mod_CollisionBIH_TraceBox, ways),
            &mut || boxes(Mod_CollisionBIH_TraceBox, ways),
        );
    }
}
