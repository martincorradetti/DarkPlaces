//! What finds places in a map, in `model_brush.c`, against its Rust replacement.

use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::mem::offset_of;
use std::ops::RangeInclusive;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::model::{Hull, Leaf, Model, Quake1, Quake3, Surface};
use dp_ffi::model_brush_bsp::*;
use dp_math::vector::Vec3;
use dp_oracle::mathlib::c_Mathlib_Init;
use dp_oracle::model_brush_bsp::*;
use dp_oracle::places::{Options, Places};
use dp_oracle::{Rng, console};
use dp_render::light_grid::Sample;

type Trace = dp_collision::trace::Trace<usize, usize>;

/// The settings are the same for all threads, so only one test runs at a time.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nothing else uses them now.
    unsafe {
        c_Mathlib_Init();
        oracle_fill_sine();
        oracle_place_settings(0, 0, 0);
    }
    guard
}

#[test]
fn layouts_match() {
    let hulls = offset_of!(Model, quake1) + offset_of!(Quake1, hulls);
    let light = |offset| offset_of!(Model, quake3) + offset;
    let rust = [
        offset_of!(Model, brush.submodel),
        offset_of!(Model, brush.plane_count),
        offset_of!(Model, brush.planes),
        offset_of!(Model, brush.node_count),
        offset_of!(Model, brush.nodes),
        offset_of!(Model, brush.leaf_count),
        offset_of!(Model, brush.leafs),
        offset_of!(Model, brush.leaf_surface_count),
        offset_of!(Model, brush.leaf_surfaces),
        offset_of!(Model, brush.cluster_count),
        offset_of!(Model, brush.cluster_size),
        offset_of!(Model, brush.clusters),
        offset_of!(Model, quake1),
        hulls,
        size_of::<Hull>(),
        offset_of!(Hull, first_node),
        offset_of!(Model, quake3),
        light(offset_of!(Quake3, light_count)),
        light(offset_of!(Quake3, light_samples)),
        light(offset_of!(Quake3, light_size)),
        light(offset_of!(Quake3, light_place)),
        offset_of!(Model, trace_line),
        size_of::<Sample>(),
        offset_of!(Sample, diffuse),
        offset_of!(Sample, pitch),
        offset_of!(Sample, yaw),
        offset_of!(Leaf, ambient_sounds),
        offset_of!(Surface, texture),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_place_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

/// Which of the many NaNs a calculation gives isn't defined.
fn bits(point: Vec3) -> [u32; 3] {
    point.map(|x| if x.is_nan() { u32::MAX } else { x.to_bits() })
}

/// How often something happened.
#[derive(Debug, Default)]
struct Counts {
    /// Boxes that touch nothing in a set, something, or aren't boxes.
    touching: [[usize; 3]; 3],
    /// Fewer clusters than there is space for, and more.
    clusters: [usize; 2],
    /// Inside of the map, and outside.
    seen: [usize; 2],
    /// Points that stayed where they are, that moved once, and more often.
    moved: [usize; 2],
    /// Views that are blocked, and free ones.
    views: [usize; 2],
    /// The same with traces.
    traces: [usize; 2],
    /// Light in the grid.
    light: usize,
}

/// A place in the map or outside, or something that isn't one.
fn point(rng: &mut Rng, size: f64) -> Vec3 {
    let mut point = [(); 3].map(|()| (rng.signed() * size * 1.2) as f32);
    match rng.below(60) {
        0 => {
            let odd = [f32::NAN, f32::INFINITY, -f32::INFINITY, 1e20, -1e9, -0.0];
            point[rng.below(3)] = odd[rng.below(6)];
            point
        }
        1..=20 => point.map(f32::round),
        _ => point,
    }
}

thread_local! {
    /// What the next trace finds.
    static FOUND: Cell<(f64, [f64; 3])> = const { Cell::new((1.0, [0.0; 3])) };
}

/// A trace that only tells what it should do.
unsafe extern "C" fn trace_line(
    model: *mut Model,
    frames: *const c_void,
    skeleton: *const c_void,
    trace: *mut c_void,
    start: *const Vec3,
    end: *const Vec3,
    solid: c_int,
    skipped: c_int,
    materials: c_int,
) {
    // SAFETY: the function under test passes valid pointers.
    unsafe {
        let text = format!(
            "{model:?} {frames:?} {skeleton:?} {:?} {:?} {solid} {skipped} {materials}\n\0",
            *start, *end
        );
        Con_Print(text.as_ptr());
        let (fraction, end) = FOUND.get();
        trace.cast::<Trace>().write(Trace {
            fraction,
            end,
            ..Trace::new()
        });
    }
}
unsafe extern "C" {
    fn Con_Print(text: *const u8);
}

/// Everything that needs no memory.
fn compare(rng: &mut Rng, map: &mut Places, size: f64, counts: &mut Counts) {
    let model = map.model();
    let place = point(rng, size);
    // SAFETY: the model is complete, everything else has the right size, and nothing changes
    // the model while something refers to it.
    unsafe {
        let leaf = c_Mod_BSP_PointInLeaf(model, &place);
        assert_eq!(leaf, Mod_BSP_PointInLeaf(model, &place));
        let visible = c_Mod_BSP_GetPVS(model, &place);
        assert_eq!(visible, Mod_BSP_GetPVS(model, &place));
        counts.seen[usize::from(visible.is_null())] += 1;

        let room = rng.below(8) as c_int;
        let [c, rust] = [
            c_Mod_Q1BSP_AmbientSoundLevelsForPoint,
            Mod_Q1BSP_AmbientSoundLevelsForPoint,
        ]
        .map(|f| {
            let mut out = [77; 8];
            f(model, &place, out.as_mut_ptr(), room);
            out
        });
        assert_eq!(c, rust);

        let reach = [0.0, 1.0, 20.0, size as f32][rng.below(4)];
        let (mins, mut maxs) = (place.map(|x| x - reach), place.map(|x| x + reach));
        if rng.below(20) == 0 {
            // Not a box, but C has a result.
            maxs = point(rng, size);
        }
        let space = [0, 1, 4, 64][rng.below(4)];
        let [c, rust] = [c_Mod_BSP_FindBoxClusters, Mod_BSP_FindBoxClusters].map(|f| {
            let mut list = [77; 65];
            (f(model, &mins, &maxs, space, list.as_mut_ptr()), list)
        });
        assert_eq!(c, rust);
        counts.clusters[usize::from(c.0 > space)] += 1;

        let (leafs, bytes) = (
            (*model).brush.leaf_count as usize,
            (*model).brush.cluster_size as usize,
        );
        // Sets with only a few.
        let mut set = |size: usize| -> Vec<u8> {
            let few = rng.below(6);
            (0..size.max(1))
                .map(|_| (0..few).fold(rng.bits() as u8, |x, _| x & rng.bits() as u8))
                .collect()
        };
        type Touching =
            unsafe extern "C" fn(*mut Model, *const u8, *const Vec3, *const Vec3) -> c_int;
        let functions: [([Touching; 2], usize); 3] = [
            ([c_Mod_BSP_BoxTouchingPVS, Mod_BSP_BoxTouchingPVS], bytes),
            (
                [c_Mod_BSP_BoxTouchingLeafPVS, Mod_BSP_BoxTouchingLeafPVS],
                leafs.div_ceil(8),
            ),
            (
                [
                    c_Mod_BSP_BoxTouchingVisibleLeafs,
                    Mod_BSP_BoxTouchingVisibleLeafs,
                ],
                leafs,
            ),
        ];
        for ((functions, size), counts) in functions.into_iter().zip(&mut counts.touching) {
            let set = set(size);
            let [c, rust] = functions.map(|f| f(model, set.as_ptr(), &mins, &maxs));
            assert_eq!(c, rust);
            counts[if c < 0 { 2 } else { c as usize }] += 1;
        }

        let radius = [4.0, 16.0, 40.0, 0.0, -3.0, f32::NAN][rng.below(16).min(5) % 6];
        let near = match map.vertices() {
            [] => place,
            all => {
                let corner = all[rng.below(all.len())];
                let by = point(rng, 10.0);
                std::array::from_fn(|i| corner[i] + by[i])
            }
        };
        let [c, rust] = [c_Mod_BSP_FindNonSolidLocation, Mod_BSP_FindNonSolidLocation].map(|f| {
            let mut out = near;
            // The engine also uses the same place for both.
            let from = &raw const out;
            f(model, from, &mut out, radius);
            bits(out)
        });
        assert_eq!(c, rust, "{near:?} {radius}");
        counts.moved[usize::from(c != bits(near))] += 1;

        let before = [(); 3].map(|()| point(rng, 1.0));
        let [c, rust] = [c_Mod_Q3BSP_LightPoint, Mod_Q3BSP_LightPoint].map(|f| {
            let [mut a, mut b, mut c] = before;
            f(model, &place, &mut a, &mut b, &mut c);
            [a, b, c].map(bits)
        });
        assert_eq!(c, rust);
        counts.light += usize::from(c[0] != bits(before[0]));

        let end = point(rng, size);
        let away = [0.0, 0.5, 30.0][rng.below(3)];
        let (low, high) = (end.map(|x| x - away), end.map(|x| x + away));
        let sight = [c_Mod_Q3BSP_TraceLineOfSight, Mod_Q3BSP_TraceLineOfSight];
        let [c, rust] = sight.map(|f| f(model, &place, &end, &low, &high));
        assert_eq!(c, rust);
        counts.views[usize::from(c)] += 1;

        // With traces.
        let part = [1.0, 0.5, 1.0 - 1e-12, f64::NAN][rng.below(4)];
        let at = end.map(|x| f64::from(x) + rng.signed() * 2.0 * f64::from(away));
        FOUND.set((part, at));
        (*model).trace_line = Some(trace_line);
        let way = rng.below(2) as c_int;
        (*model).brush.submodel = way;
        oracle_place_settings(0, 0, 1 - way);
        let [c, rust] = sight.map(|f| (f(model, &place, &end, &low, &high), console()));
        assert!(!c.1.is_empty());
        assert_eq!(c, rust);
        counts.traces[usize::from(c.0)] += 1;
        (*model).brush.submodel = 0;
        oracle_place_settings(0, 0, 0);
    }
}

/// As in a map without data for what is visible.
///
/// # Safety
///
/// The model must be complete.
unsafe fn remove_clusters(model: *mut Model) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let brush = &mut (*model).brush;
        (brush.cluster_count, brush.cluster_size, brush.clusters) = (0, 0, null());
    }
}

fn random_options(rng: &mut Rng) -> Options {
    Options {
        size: [30.0, 200.0, 2000.0][rng.below(3)],
        nodes: [1, 1 + rng.below(20), 1 + rng.below(400)][rng.below(3)],
        deep: false,
        slanted: [0, 3, 8][rng.below(3)],
        clusters: 1 + rng.bits() as usize % [9, 200][rng.below(2)],
        surfaces: [0, rng.below(40)][rng.below(4).min(1)],
    }
}

#[test]
fn places_match() {
    let _engine = engine();
    let mut rng = Rng(83);
    let mut counts = Counts::default();
    for round in 0..3000 {
        let options = random_options(&mut rng);
        let mut map = Places::new(&mut rng, &options);
        let model = map.model();
        // SAFETY: the numbers are only for these functions. A part of a map starts at
        // another node.
        unsafe {
            match round % 40 {
                0 => remove_clusters(model),
                1 => (*model).brush.leaf_count = 0,
                2 => (*model).quake3.light_count = 0,
                3..=12 => {
                    let node = rng.below(options.nodes) as c_int;
                    (*model).quake1.hulls[0].first_node = node;
                }
                _ => {}
            }
        }
        if round % 40 == 1 {
            // SAFETY: the model is complete, but has no leafs, so nothing looks at them.
            unsafe {
                let functions = [
                    c_Mod_BSP_BoxTouchingLeafPVS,
                    Mod_BSP_BoxTouchingLeafPVS,
                    c_Mod_BSP_BoxTouchingVisibleLeafs,
                    Mod_BSP_BoxTouchingVisibleLeafs,
                ];
                let place = [0.0; 3];
                assert_eq!(functions.map(|f| f(model, &0, &place, &place)), [1; 4]);
            }
            continue;
        }
        for _ in 0..80 {
            compare(&mut rng, &mut map, options.size, &mut counts);
        }
    }
    println!("{counts:?}");
    assert!(counts.touching.iter().flatten().all(|&count| count > 100));
    let all = [counts.clusters, counts.seen, counts.views, counts.traces];
    assert!(all.iter().flatten().all(|&count| count > 10_000));
    assert!(counts.light > 100_000 && counts.moved[1] > 5000);
}

#[test]
fn deep_trees_run_out_of_space() {
    let _engine = engine();
    let mut rng = Rng(84);
    let mut counts = Counts::default();
    let mut most = 0;
    for depth in [1000, 1022, 1023, 1024, 1025, 1026, 1100, 1400] {
        for _ in 0..12 {
            let mut map = Places::new(
                &mut rng,
                &Options {
                    size: 2.0,
                    nodes: depth,
                    deep: true,
                    slanted: 0,
                    clusters: 5000,
                    surfaces: 0,
                },
            );
            for _ in 0..30 {
                compare(&mut rng, &mut map, 2.0, &mut counts);
            }
            // A box around everything has to wait with each node.
            let (mins, maxs) = ([-3.0; 3], [3.0; 3]);
            // SAFETY: the model is complete, and there is enough space.
            let [c, rust] = [c_Mod_BSP_FindBoxClusters, Mod_BSP_FindBoxClusters].map(|f| unsafe {
                let mut list = vec![77; 1500];
                let count = f(map.model(), &mins, &maxs, 1500, list.as_mut_ptr());
                (count, list)
            });
            assert_eq!(c, rust);
            most = most.max(c.0);
            let expected: RangeInclusive<c_int> = match depth {
                ..=1024 => depth as c_int + 1..=depth as c_int + 1,
                // Some are left out, unless there is always only one that waits.
                _ => 1025..=depth as c_int + 1,
            };
            assert!(expected.contains(&c.0), "{depth}: {}", c.0);
            // The set has only the last leaf, which is the first or the last to be found.
            // SAFETY: as above.
            unsafe {
                let count = (*map.model()).brush.leaf_count as usize;
                for leaf in [0, 1, 1023, 1024, count - 1].map(|leaf| leaf.min(count - 1)) {
                    let mut set = vec![0; count];
                    set[leaf] = 1;
                    let functions = [
                        c_Mod_BSP_BoxTouchingVisibleLeafs,
                        Mod_BSP_BoxTouchingVisibleLeafs,
                    ];
                    let [c, rust] = functions.map(|f| f(map.model(), set.as_ptr(), &mins, &maxs));
                    assert_eq!(c, rust);
                    counts.touching[2][c as usize] += 1;
                }
            }
        }
    }
    println!("{most} {counts:?}");
    assert!(most > 1025 && counts.touching[2][0] > 20);
}

#[test]
fn everything_near_a_place_matches() {
    let _engine = engine();
    let mut rng = Rng(85);
    let mut buffers = [null_mut::<u8>(); 2];
    // Everything is visible, new buffers, and what is in the buffer stays.
    let mut counts = [0; 3];
    let mut last = 0;
    // SAFETY: the models are complete, and the buffers come from the same memory.
    unsafe {
        let start = oracle_allocations();
        for round in 0..3000 {
            let options = random_options(&mut rng);
            let mut map = Places::new(&mut rng, &options);
            let model = map.model();
            if round % 40 == 0 {
                remove_clusters(model);
            }
            for _ in 0..40 {
                let (novis, trippy) = (rng.below(20) / 19, rng.below(20) / 19);
                oracle_place_settings(novis as c_int, trippy as c_int, 0);
                let place = point(&mut rng, options.size);
                let radius = [0.0, 2.0, 8.0, 100.0, -1.0, f32::NAN][rng.below(12).min(5)];
                let merge = rng.below(2) == 0;
                let size = (*model).brush.cluster_size as usize;
                let mut functions = [c_Mod_BSP_FatPVS, Mod_BSP_FatPVS].into_iter();
                let [c, rust] = buffers.each_mut().map(|buffer| {
                    let f = functions.next().unwrap();
                    assert_eq!(f(model, &place, radius, buffer, oracle_pool(), merge), size);
                    if size == 0 {
                        assert!(buffer.is_null());
                        return &[][..];
                    }
                    std::slice::from_raw_parts(*buffer, size)
                });
                assert_eq!(c, rust);
                let blocks = if size > 0 { 2 } else { 0 };
                assert_eq!(oracle_allocations(), start + blocks);
                counts[0] += usize::from(c.iter().all(|&x| x == 0xff));
                counts[1] += usize::from(size != last);
                counts[2] += usize::from(merge && size == last);
                last = size;
            }
        }
        oracle_place_settings(0, 0, 0);
        for buffer in buffers {
            _Mem_Free(buffer.cast(), null(), 0);
        }
    }
    println!("{counts:?}");
    assert!(counts.iter().all(|&count| count > 1000 && count < 100_000));
}

#[test]
fn no_map_is_no_problem() {
    let _engine = engine();
    let place = [1.0, 2.0, -0.0];
    // SAFETY: without a model, there is only the place.
    unsafe {
        for f in [c_Mod_BSP_PointInLeaf, Mod_BSP_PointInLeaf] {
            assert!(f(null_mut(), &place).is_null());
        }
        for f in [c_Mod_BSP_FindNonSolidLocation, Mod_BSP_FindNonSolidLocation] {
            let mut out = [0.0; 3];
            f(null_mut(), &place, &mut out, 8.0);
            assert_eq!(bits(out), bits(place));
        }
        for f in [
            c_Mod_Q1BSP_AmbientSoundLevelsForPoint,
            Mod_Q1BSP_AmbientSoundLevelsForPoint,
        ] {
            let mut out = [7; 6];
            f(null_mut(), &place, out.as_mut_ptr(), 5);
            assert_eq!(out, [0, 0, 0, 0, 0, 7]);
        }
    }
}
