use std::ffi::{c_int, c_void};
use std::hint::black_box;
use std::ptr::{null, null_mut};

use dp_ffi::model::{Leaf, Model};
use dp_ffi::model_brush_bsp::*;
use dp_math::vector::Vec3;
use dp_oracle::Rng;
use dp_oracle::mathlib::c_Mathlib_Init;
use dp_oracle::model_brush_bsp::*;
use dp_oracle::places::{Options, Places};

use crate::Bench;

type PointInLeaf = unsafe extern "C" fn(*mut Model, *const Vec3) -> *const Leaf;
type Touching = unsafe extern "C" fn(*mut Model, *const u8, *const Vec3, *const Vec3) -> c_int;
type FindBoxClusters =
    unsafe extern "C" fn(*mut Model, *const Vec3, *const Vec3, c_int, *mut c_int) -> c_int;
type FatPvs =
    unsafe extern "C" fn(*mut Model, *const Vec3, f32, *mut *mut u8, *mut c_void, bool) -> usize;
type Sight =
    unsafe extern "C" fn(*mut Model, *const Vec3, *const Vec3, *const Vec3, *const Vec3) -> bool;
type GetPvs = unsafe extern "C" fn(*mut Model, *const Vec3) -> *const u8;
type LightPoint = unsafe extern "C" fn(*mut Model, *const Vec3, *mut Vec3, *mut Vec3, *mut Vec3);
type FindPlace = unsafe extern "C" fn(*mut Model, *const Vec3, *mut Vec3, f32);

pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses these tables and settings.
    unsafe {
        c_Mathlib_Init();
        oracle_fill_sine();
        oracle_place_settings(0, 0, 0);
    }
    // As many things as in a map.
    let mut rng = Rng(92);
    let options = Options {
        size: 3000.0,
        nodes: 6000,
        deep: false,
        slanted: 1,
        clusters: 2000,
        surfaces: 3000,
    };
    let mut map = Places::new(&mut rng, &options);
    let model = map.model();
    // SAFETY: a complete model.
    let (leafs, bytes) = unsafe {
        (
            (*model).brush.leaf_count as usize,
            (*model).brush.cluster_size as usize,
        )
    };
    let mut points = |size: f64| -> Vec<Vec3> {
        (0..64)
            .map(|_| [(); 3].map(|()| (rng.signed() * size) as f32))
            .collect()
    };
    let (places, ends) = (points(3000.0), points(3000.0));
    // Players and other things, and lights.
    let small = |p: &Vec3| (p.map(|x| x - 32.0), p.map(|x| x + 32.0));
    let large = |p: &Vec3| (p.map(|x| x - 300.0), p.map(|x| x + 300.0));

    let run = |f: PointInLeaf| {
        for place in &places {
            // SAFETY: the model is complete, here and below.
            black_box(unsafe { f(model, place) });
        }
    };
    bench.compare(
        "BSP PointInLeaf, 64",
        &mut || run(c_Mod_BSP_PointInLeaf),
        &mut || run(Mod_BSP_PointInLeaf),
    );

    // Nothing is visible, so this looks at all leafs in the box, or everything is.
    for (what, fill) in [("none", 0), ("all", 0xff)] {
        let set = vec![fill; leafs.max(bytes)];
        for (functions, name) in [
            (
                [
                    c_Mod_BSP_BoxTouchingVisibleLeafs as Touching,
                    Mod_BSP_BoxTouchingVisibleLeafs,
                ],
                "VisibleLeafs",
            ),
            ([c_Mod_BSP_BoxTouchingPVS, Mod_BSP_BoxTouchingPVS], "PVS"),
            (
                [c_Mod_BSP_BoxTouchingLeafPVS, Mod_BSP_BoxTouchingLeafPVS],
                "LeafPVS",
            ),
        ] {
            let run = |f: Touching| {
                for place in &places {
                    let (mins, maxs) = small(place);
                    // SAFETY: as above, and the set is large enough.
                    black_box(unsafe { f(model, set.as_ptr(), &mins, &maxs) });
                }
            };
            let [c, rust] = functions;
            bench.compare(
                &format!("BSP BoxTouching{name}, {what}"),
                &mut || run(c),
                &mut || run(rust),
            );
        }
    }

    for (name, large_box) in [("small", false), ("large", true)] {
        let run = |f: FindBoxClusters| {
            let mut list = [0; 16];
            for place in &places {
                let (mins, maxs) = if large_box {
                    large(place)
                } else {
                    small(place)
                };
                // SAFETY: as above.
                black_box(unsafe { f(model, &mins, &maxs, 16, list.as_mut_ptr()) });
            }
        };
        bench.compare(
            &format!("BSP FindBoxClusters, {name}"),
            &mut || run(c_Mod_BSP_FindBoxClusters),
            &mut || run(Mod_BSP_FindBoxClusters),
        );
    }

    let mut buffer = null_mut();
    let mut run = |f: FatPvs| {
        for place in &places {
            // SAFETY: as above. Both versions use the same memory.
            black_box(unsafe { f(model, place, 8.0, &mut buffer, oracle_pool(), false) });
        }
    };
    let cell = std::cell::RefCell::new(&mut run);
    bench.compare(
        "BSP FatPVS, 64",
        &mut || cell.borrow_mut()(c_Mod_BSP_FatPVS),
        &mut || cell.borrow_mut()(Mod_BSP_FatPVS),
    );
    // SAFETY: from this pool, and nothing uses it anymore.
    unsafe { _Mem_Free(buffer.cast(), null(), 0) };

    let run = |f: Sight| {
        for (start, end) in places.iter().zip(&ends) {
            let (mins, maxs) = small(end);
            // SAFETY: as above.
            black_box(unsafe { f(model, start, end, &mins, &maxs) });
        }
    };
    bench.compare(
        "BSP TraceLineOfSight, 64",
        &mut || run(c_Mod_Q3BSP_TraceLineOfSight),
        &mut || run(Mod_Q3BSP_TraceLineOfSight),
    );

    let run = |f: GetPvs| {
        for place in &places {
            // SAFETY: as above.
            black_box(unsafe { f(model, place) });
        }
    };
    bench.compare("BSP GetPVS, 64", &mut || run(c_Mod_BSP_GetPVS), &mut || {
        run(Mod_BSP_GetPVS)
    });

    let run = |f: LightPoint| {
        for place in &places {
            let (mut a, mut b, mut c) = ([0.0; 3], [0.0; 3], [0.0; 3]);
            // SAFETY: as above.
            unsafe { f(model, place, &mut a, &mut b, &mut c) };
            black_box((a, b, c));
        }
    };
    bench.compare(
        "BSP LightPoint, 64",
        &mut || run(c_Mod_Q3BSP_LightPoint),
        &mut || run(Mod_Q3BSP_LightPoint),
    );

    let run = |f: FindPlace| {
        for place in &places {
            let mut out = [0.0; 3];
            // SAFETY: as above.
            unsafe { f(model, place, &mut out, 16.0) };
            black_box(out);
        }
    };
    bench.compare(
        "BSP FindNonSolidLocation, 64",
        &mut || run(c_Mod_BSP_FindNonSolidLocation),
        &mut || run(Mod_BSP_FindNonSolidLocation),
    );
}
