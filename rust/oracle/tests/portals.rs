//! `portals.c` against its Rust replacement.

use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr;
use std::sync::{Mutex, PoisonError};

use dp_ffi::model::{Bone, Leaf, MapPlane, Mesh, Model, Node, Place, Portal, Surface};
use dp_ffi::portals::Portal_Visibility;
use dp_geometry::polygon::Plane;
use dp_geometry::portals::Bounds;
use dp_oracle::maps::{Map, Options};
use dp_oracle::{Rng, console, portals::*};

#[test]
fn layouts_match() {
    let plane = offset_of!(MapPlane, plane);
    let bounds = offset_of!(Place, bounds);
    let brush = offset_of!(Model, brush);
    let rust = [
        size_of::<MapPlane>(),
        plane + offset_of!(Plane<f32>, normal),
        plane + offset_of!(Plane<f32>, dist),
        offset_of!(MapPlane, axis),
        size_of::<Node>(),
        offset_of!(Node, place.plane),
        offset_of!(Node, place.portals),
        bounds,
        offset_of!(Node, children),
        size_of::<Leaf>(),
        offset_of!(Leaf, place.plane),
        offset_of!(Leaf, place.portals),
        bounds,
        offset_of!(Leaf, cluster),
        offset_of!(Leaf, surface_count),
        offset_of!(Leaf, surfaces),
        offset_of!(Leaf, portal_mark),
        size_of::<Portal>(),
        offset_of!(Portal, next),
        offset_of!(Portal, to),
        offset_of!(Portal, point_count),
        offset_of!(Portal, points),
        offset_of!(Portal, plane),
        size_of::<[f32; 3]>(),
        size_of::<Surface>(),
        offset_of!(Surface, triangle_count),
        offset_of!(Surface, first_triangle),
        offset_of!(Surface, bounds),
        offset_of!(Surface, bounds) + offset_of!(Bounds, maxs),
        size_of::<Mesh>(),
        offset_of!(Mesh, triangle_count),
        offset_of!(Mesh, elements),
        offset_of!(Mesh, vertex_count),
        offset_of!(Mesh, vertices),
        offset_of!(Model, surface_count),
        offset_of!(Model, surfaces),
        offset_of!(Model, mesh),
        brush,
        offset_of!(Model, brush.nodes),
        offset_of!(Model, brush.leaf_count),
        offset_of!(Model, brush.leafs),
        offset_of!(Mesh, tangents),
        offset_of!(Mesh, normals),
        offset_of!(Mesh, blend_weights),
        offset_of!(Mesh, blend_count),
        offset_of!(Mesh, blends),
        size_of::<Bone>(),
        offset_of!(Bone, parent),
        offset_of!(Model, bone_count),
        offset_of!(Model, bones),
        offset_of!(Model, pose_scale),
        offset_of!(Model, pose_count),
        offset_of!(Model, poses),
        offset_of!(Model, base_pose_inverse),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_model_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

type Function = unsafe extern "C" fn(
    *const Model,
    *const [f32; 3],
    *mut c_int,
    *mut u8,
    *mut c_int,
    *mut c_int,
    *mut u8,
    *mut c_int,
    *const MapPlane,
    c_int,
    c_int,
    *const [f32; 3],
    *const [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
    *mut u8,
    *mut u8,
    *mut u8,
);

struct Search {
    eye: [f32; 3],
    planes: Vec<MapPlane>,
    exact: bool,
    bounds: Bounds,
    /// Which results to ask for, as a bit each.
    wanted: usize,
    /// What the bit sets contain before.
    marked: u8,
}

#[derive(Debug, PartialEq)]
struct Outcome {
    leafs: (Vec<c_int>, Vec<u8>, c_int),
    surfaces: (Vec<c_int>, Vec<u8>, c_int),
    triangles: [Vec<u8>; 2],
    bounds: [[u32; 3]; 2],
    visiting: Vec<u8>,
    console: Vec<u8>,
}

/// The C version has buffers that all threads share.
static LOCK: Mutex<()> = Mutex::new(());

fn search(function: Function, map: &Map, search: &Search) -> Outcome {
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let list = |count: usize| (vec![-7; count], vec![search.marked; count.div_ceil(8)], 77);
    let mut leafs = list(map.leafs.len());
    let mut surfaces = list(map.surfaces.len());
    let marks = vec![search.marked; map.elements.len().div_ceil(8)];
    let mut triangles = [marks.clone(), marks];
    let mut mins = search.eye.map(|v| v + 10.0);
    let mut maxs = search.eye.map(|v| v - 10.0);
    let mut visiting = vec![0; map.leafs.len().div_ceil(8)];
    let wanted = |bit: usize| search.wanted >> bit & 1 != 0;
    let or_null = |bit: usize, data: *mut u8| if wanted(bit) { data } else { ptr::null_mut() };
    let box_or_null = |data: *mut [f32; 3]| if wanted(4) { data } else { ptr::null_mut() };
    // SAFETY: a complete map, and buffers of the sizes that belong to it.
    unsafe {
        function(
            map.model(),
            &search.eye,
            leafs.0.as_mut_ptr(),
            or_null(0, leafs.1.as_mut_ptr()),
            if wanted(5) {
                &mut leafs.2
            } else {
                ptr::null_mut()
            },
            surfaces.0.as_mut_ptr(),
            or_null(1, surfaces.1.as_mut_ptr()),
            if wanted(5) {
                &mut surfaces.2
            } else {
                ptr::null_mut()
            },
            search.planes.as_ptr(),
            search.planes.len() as c_int,
            search.exact.into(),
            &search.bounds.mins,
            &search.bounds.maxs,
            box_or_null(&mut mins),
            box_or_null(&mut maxs),
            or_null(2, triangles[0].as_mut_ptr()),
            or_null(3, triangles[1].as_mut_ptr()),
            visiting.as_mut_ptr(),
        );
    }
    Outcome {
        leafs,
        surfaces,
        triangles,
        bounds: [mins, maxs].map(|v| v.map(f32::to_bits)),
        visiting,
        console: console(),
    }
}

fn random_search(rng: &mut Rng, map: &Map) -> Search {
    let leaf = &map.leafs[rng.below(map.leafs.len())];
    let bounds = leaf.place.bounds;
    let mut eye = std::array::from_fn(|i| {
        let (min, max) = (bounds.mins[i], bounds.maxs[i]);
        min + (max - min) * (rng.signed() as f32 + 1.0) / 2.0
    });
    if rng.below(8) == 0 {
        // On a wall, or very close to it.
        let axis = rng.below(3);
        eye[axis] = bounds.mins[axis] + rng.signed() as f32 * 0.2;
    }
    let reach = [60.0, 300.0, 5000.0][rng.below(3)];
    let planes = (0..[0, rng.below(6)][rng.below(2)])
        .map(|_| {
            let direction: [f32; 3] = std::array::from_fn(|_| rng.signed() as f32);
            let length = direction.iter().map(|v| v * v).sum::<f32>().sqrt();
            let normal = direction.map(|v| v / length);
            let dist = (0..3).map(|i| normal[i] * eye[i]).sum::<f32>() - 20.0;
            MapPlane {
                plane: Plane { normal, dist },
                axis: 3,
                signs: 0,
            }
        })
        .collect();
    Search {
        eye,
        planes,
        exact: rng.below(4) != 0,
        bounds: Bounds {
            mins: eye.map(|v| v - reach),
            maxs: eye.map(|v| v + reach),
        },
        // Usually everything.
        wanted: if rng.below(4) == 0 { rng.below(64) } else { 63 },
        marked: if rng.below(8) == 0 { 0x41 } else { 0 },
    }
}

/// Compares searches, and returns how many leafs and triangles were found, and how
/// often there was a message.
fn compare(rng: &mut Rng, map: &Map, searches: usize) -> [usize; 3] {
    let mut totals = [0; 3];
    for _ in 0..searches {
        let what = random_search(rng, map);
        let c = search(c_Portal_Visibility, map, &what);
        let rust = search(Portal_Visibility, map, &what);
        assert_eq!(rust, c);
        assert!(c.visiting.iter().all(|&bits| bits == 0));
        totals[0] += c.leafs.2 as usize;
        totals[1] += c.triangles[0]
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>();
        totals[2] += usize::from(!c.console.is_empty());
    }
    totals
}

#[test]
fn searches_match() {
    let mut rng = Rng(50);
    let mut totals = [0; 3];
    for _ in 0..6_000 {
        let options = Options {
            size: std::array::from_fn(|_| 1 + rng.below(4)),
            turned: rng.below(2) == 0,
            corners: [4, 9, 20][rng.below(3)],
            open: 3 + rng.below(3),
            confused: rng.below(4) == 0,
            straight: false,
        };
        let map = Map::new(&mut rng, options);
        let new = compare(&mut rng, &map, 10);
        totals = std::array::from_fn(|i| totals[i] + new[i]);
    }
    println!("{totals:?}");
    assert!(totals[0] > 100_000 && totals[1] > 100_000, "{totals:?}");
}

/// Long corridors with round openings need more planes than there is room for.
#[test]
fn searches_without_enough_planes_match() {
    let mut rng = Rng(51);
    let mut totals = [0; 3];
    for i in 0..400 {
        let options = Options {
            size: [40, 1, 1],
            turned: i % 2 == 0,
            corners: [60, 256][i % 2],
            open: 8,
            confused: false,
            straight: true,
        };
        let map = Map::new(&mut rng, options);
        let new = compare(&mut rng, &map, 10);
        totals = std::array::from_fn(|i| totals[i] + new[i]);
    }
    println!("{totals:?}");
    assert!(totals[2] > 100, "{totals:?}");
}

#[test]
fn models_that_are_not_maps_match() {
    let map = Map::new(
        &mut Rng(52),
        Options {
            size: [1; 3],
            turned: false,
            corners: 4,
            open: 8,
            confused: false,
            straight: false,
        },
    );
    // SAFETY: only returns a number.
    let empty = vec![0_u128; unsafe { oracle_model_size() }.div_ceil(16)];
    for model in [ptr::null(), empty.as_ptr().cast()] {
        let messages = [c_Portal_Visibility as Function, Portal_Visibility].map(|function| {
            let mut count = 77;
            let (list, set) = (ptr::null_mut(), ptr::null_mut());
            let zero = [0.0; 3];
            // SAFETY: both functions return early, so they don't use the rest.
            unsafe {
                function(
                    model,
                    &zero,
                    list,
                    set,
                    &mut count,
                    list,
                    set,
                    &mut count,
                    ptr::null(),
                    0,
                    0,
                    &zero,
                    &zero,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    set,
                    set,
                    set,
                );
            }
            assert_eq!(count, 77);
            console()
        });
        assert!(!messages[0].is_empty());
        assert_eq!(messages[0], messages[1]);
    }
    drop(map);
}
