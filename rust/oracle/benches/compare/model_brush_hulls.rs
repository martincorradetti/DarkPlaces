use std::ffi::{c_int, c_void};
use std::hint::black_box;
use std::ptr::null;

use dp_ffi::collision::{Surface, Trace};
use dp_ffi::model::Model;
use dp_ffi::model_brush_hulls::*;
use dp_math::vector::Vec3;
use dp_oracle::Rng;
use dp_oracle::hulls::Hulls;
use dp_oracle::model_brush_hulls::*;
use dp_oracle::places::Options;

use crate::Bench;

type Line = unsafe extern "C" fn(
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
type Boxed = unsafe extern "C" fn(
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
type Point = unsafe extern "C" fn(*mut Model, c_int, *const Vec3) -> c_int;
type Light = unsafe extern "C" fn(*mut Model, *const Vec3, *mut Vec3, *mut Vec3, *mut Vec3);
type Clip = unsafe extern "C" fn(
    *mut Trace,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    *const Vec3,
    c_int,
    c_int,
    c_int,
    c_int,
    c_int,
    Surface,
);

pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses these settings.
    unsafe { oracle_hull_settings(1, 3.0, 0, [1.0; 256].as_ptr()) };
    let mut rng = Rng(93);
    // As many nodes as in a map.
    let options = Options {
        size: 3000.0,
        nodes: 6000,
        deep: false,
        slanted: 1,
        clusters: 1,
        surfaces: 0,
    };
    let mut map = Hulls::new(&mut rng, &options);
    let model = map.model();
    // SAFETY: the model is complete.
    unsafe {
        let quake1 = &mut (*model).quake1;
        for hull in &mut quake1.hulls[..4] {
            hull.first_node = 0;
        }
        assert!(!quake1.light_data.is_null());
    }
    let mut points = |size: f64| -> Vec<Vec3> {
        (0..64)
            .map(|_| [(); 3].map(|()| (rng.signed() * size) as f32))
            .collect()
    };
    let (starts, ways) = (points(3000.0), points(300.0));
    let ends = |by: f32| -> Vec<Vec3> {
        let both = starts.iter().zip(&ways);
        both.map(|(a, b)| std::array::from_fn(|i| a[i] + b[i] * by))
            .collect()
    };
    let (near, far) = (ends(0.1), ends(5.0));
    let mut trace = Trace::new();
    let trace = &raw mut trace;

    // Lines stop at solid space, or only where there is nothing at all, so that they get far.
    for (name, solid, ends) in [("near", 1, &near), ("far", 1, &far), ("all", 0, &far)] {
        let line = |f: Line| {
            for (start, end) in starts.iter().zip(ends) {
                // SAFETY: the model is complete, here and below.
                unsafe { f(model, null(), null(), trace, start, end, solid, 0, 0) };
                black_box(trace);
            }
        };
        bench.compare(
            &format!("Q1BSP TraceLine {name}, 64"),
            &mut || line(c_Mod_Q1BSP_TraceLine),
            &mut || line(Mod_Q1BSP_TraceLine),
        );
        bench.compare(
            &format!("Q1BSP TraceLineAgainstSurfaces {name}"),
            &mut || line(c_Mod_Q1BSP_TraceLineAgainstSurfaces),
            &mut || line(Mod_Q1BSP_TraceLineAgainstSurfaces),
        );
        let (mins, maxs) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        let moved = |f: Boxed| {
            for (start, end) in starts.iter().zip(ends) {
                // SAFETY: as above.
                unsafe {
                    f(
                        model,
                        null(),
                        null(),
                        trace,
                        start,
                        &mins,
                        &maxs,
                        end,
                        solid,
                        0,
                        0,
                    );
                }
                black_box(trace);
            }
        };
        bench.compare(
            &format!("Q1BSP TraceBox {name}, 64"),
            &mut || moved(c_Mod_Q1BSP_TraceBox),
            &mut || moved(Mod_Q1BSP_TraceBox),
        );
    }

    let point = |f: Point| {
        for start in &starts {
            // SAFETY: as above.
            black_box(unsafe { f(model, 0, start) });
        }
    };
    bench.compare(
        "Q1BSP PointSuperContents, 64",
        &mut || point(c_Mod_Q1BSP_PointSuperContents),
        &mut || point(Mod_Q1BSP_PointSuperContents),
    );

    let light = |f: Light| {
        for start in &starts {
            let (mut a, mut b, mut c) = ([0.0; 3], [0.0; 3], [0.0; 3]);
            // SAFETY: as above.
            unsafe { f(model, start, &mut a, &mut b, &mut c) };
            black_box((a, b, c));
        }
    };
    bench.compare(
        "BSP LightPoint of floors, 64",
        &mut || light(c_Mod_BSP_LightPoint),
        &mut || light(Mod_BSP_LightPoint),
    );

    // A player who moves near another.
    let clip = |f: Clip| {
        let (mins, maxs) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        for (start, end) in ways.iter().zip(&near) {
            // SAFETY: only values.
            unsafe {
                f(
                    trace, &mins, &maxs, start, &mins, &maxs, end, 1, 0, 0, 1, 0, None,
                );
            }
            black_box(trace);
        }
    };
    bench.compare(
        "ClipTrace_Box, 64",
        &mut || clip(c_Collision_ClipTrace_Box),
        &mut || clip(Collision_ClipTrace_Box),
    );
}
