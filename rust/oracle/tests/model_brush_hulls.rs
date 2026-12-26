//! What traces lines and boxes through maps of Quake 1, in `model_brush.c`, against its Rust
//! replacement.

use std::ffi::{c_int, c_void};
use std::mem::{offset_of, zeroed};
use std::ptr::{NonNull, null};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_collision::hull::ClipNode;
use dp_ffi::collision::{Surface as Hit, Trace};
use dp_ffi::model::{
    Hull, Leaf, Lightmap, MapPlane, Model, Node, Quake1, Surface, Texture, TextureInfo,
};
use dp_ffi::model_brush_hulls::*;
use dp_math::vector::Vec3;
use dp_oracle::Rng;
use dp_oracle::hulls::Hulls;
use dp_oracle::model_brush_hulls::*;
use dp_oracle::places::Options;
use dp_oracle::r_lightning::oracle_change_value;

/// How bright the lights are.
fn brightness() -> [f32; 256] {
    std::array::from_fn(|i| i as f32 * 0.0084)
}

/// The settings are the same for all threads, so only one test runs at a time.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    set(1, 3.0, 0);
    // How far from a surface things stop, as in the engine.
    for nudge in dp_oracle::collision::settings()[0] {
        // SAFETY: a setting, and nothing else uses it now.
        unsafe { oracle_change_value(nudge, 0.03125) };
    }
    guard
}

fn set(out_of_solid: c_int, cutoff: f32, textures: c_int) {
    // SAFETY: nothing else uses them now.
    unsafe { oracle_hull_settings(out_of_solid, cutoff, textures, brightness().as_ptr()) };
}

#[test]
fn layouts_match() {
    let rust = [
        offset_of!(Hull, nodes),
        offset_of!(Hull, planes),
        offset_of!(Hull, last_node),
        offset_of!(Hull, size),
        offset_of!(Hull, size) + 24,
        size_of::<ClipNode>(),
        offset_of!(ClipNode, children),
        offset_of!(Model, quake1) + offset_of!(Quake1, light_data),
        offset_of!(Model, brush.formats),
        offset_of!(Surface, lightmap),
        size_of::<Lightmap>(),
        offset_of!(Lightmap, texinfo),
        offset_of!(Lightmap, styles),
        offset_of!(Lightmap, samples),
        offset_of!(Lightmap, texture_mins),
        offset_of!(Lightmap, extents),
        offset_of!(TextureInfo, axes),
        size_of::<TextureInfo>(),
        offset_of!(Node, first_surface),
        offset_of!(Node, surface_count),
        offset_of!(Leaf, native_contents),
        offset_of!(Texture, base_material),
        offset_of!(Texture, material),
        offset_of!(Texture, current),
        offset_of!(Texture, surface_flags),
        offset_of!(Texture, contents),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_hull_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

/// Which of the many NaNs a calculation gives isn't defined. Everything else has its own text, also
/// the zero with a sign.
fn text(trace: &Trace) -> String {
    format!("{trace:?}")
}

fn bits(point: Vec3) -> [u32; 3] {
    point.map(|x| if x.is_nan() { u32::MAX } else { x.to_bits() })
}

/// How often something happened.
#[derive(Debug, Default)]
struct Counts {
    /// For points, lines, lines to surfaces, and boxes: nothing in the way, something, a start in
    /// something solid, nothing else than that, and water.
    traces: [[usize; 5]; 4],
    /// Something with a texture.
    textures: usize,
    /// Views that are blocked, and free ones.
    views: [usize; 2],
    /// Points without light below them, and with.
    light: [usize; 2],
    /// What contents there are at a point.
    contents: std::collections::BTreeMap<c_int, usize>,
}

impl Counts {
    fn add(&mut self, kind: usize, trace: &Trace) {
        let counts = &mut self.traces[kind];
        counts[usize::from(trace.fraction < 1.0)] += 1;
        counts[2] += usize::from(trace.start_solid);
        counts[3] += usize::from(trace.all_solid);
        counts[4] += usize::from(trace.in_water);
    }
}

/// A place in the map or outside, or something that isn't one.
fn point(rng: &mut Rng, map: &Hulls, size: f64) -> Vec3 {
    let mut point = [(); 3].map(|()| (rng.signed() * size * 1.2) as f32);
    match rng.below(100) {
        0 => {
            let odd = [f32::NAN, f32::INFINITY, -f32::INFINITY, 1e20, -1e9, -0.0];
            point[rng.below(3)] = odd[rng.below(6)];
        }
        // Exactly on a plane, if it is along an axis.
        1..=20 => {
            let nth = rng.below(map.distances().len());
            point[rng.below(3)] = map.distances().nth(nth).unwrap();
        }
        21..=40 => point = point.map(f32::round),
        _ => {}
    }
    point
}

/// Where a line ends that starts there.
fn end(rng: &mut Rng, map: &Hulls, start: Vec3, size: f64) -> Vec3 {
    let any = point(rng, map, size);
    match rng.below(10) {
        0 => start,
        1..=3 => {
            let mut end = start;
            let axis = rng.below(3);
            end[axis] = any[axis];
            end
        }
        // Not far.
        4 => std::array::from_fn(|i| start[i] + any[i] * 0.01),
        _ => any,
    }
}

type Point = unsafe extern "C" fn(
    *mut Model,
    *const c_void,
    *const c_void,
    *mut Trace,
    *const Vec3,
    c_int,
    c_int,
    c_int,
);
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

/// A trace that a function has to replace.
fn old() -> Trace {
    Trace {
        fraction: 0.3,
        solid_contents: 77,
        start_found: true,
        end: [5.0; 3],
        start_depth: 9.0,
        ..Trace::new()
    }
}

fn compare(rng: &mut Rng, map: &mut Hulls, size: f64, counts: &mut Counts) {
    let start = point(rng, map, size);
    let end = end(rng, map, start, size);
    let model = map.model();
    let solid = [0x1, 0x11, 0x1000, 0x1f, 0, -1][rng.below(16) % 6];
    let skipped = [0, 0, 0, 0x1000, 0x80][rng.below(5)];
    let materials = [0, 0, 0x200, 0x2][rng.below(4)];
    // SAFETY: the model is complete, and everything else has the right size.
    unsafe {
        let points: [Point; 2] = [c_Mod_Q1BSP_TracePoint, Mod_Q1BSP_TracePoint];
        let [c, rust] = points.map(|f| {
            let mut trace = old();
            f(
                model,
                null(),
                null(),
                &mut trace,
                &start,
                solid,
                skipped,
                materials,
            );
            trace
        });
        assert_eq!(text(&c), text(&rust));
        counts.add(0, &c);
        let lines: [[Line; 2]; 2] = [
            [c_Mod_Q1BSP_TraceLine, Mod_Q1BSP_TraceLine],
            [
                c_Mod_Q1BSP_TraceLineAgainstSurfaces,
                Mod_Q1BSP_TraceLineAgainstSurfaces,
            ],
        ];
        for (i, functions) in lines.into_iter().enumerate() {
            let [c, rust] = functions.map(|f| {
                let mut trace = old();
                f(
                    model,
                    null(),
                    null(),
                    &mut trace,
                    &start,
                    &end,
                    solid,
                    skipped,
                    materials,
                );
                trace
            });
            assert_eq!(text(&c), text(&rust), "{i} {start:?} {end:?}");
            counts.add(i + 1, &c);
            if i == 1 {
                counts.textures += usize::from(c.hit_texture.is_some());
            }
        }

        // The sizes around those where another tree is used, and boxes that aren't around the origin.
        let mins = [(); 3].map(|()| [-16.0, -32.0, 0.0, -1.0, 7.3][rng.below(5)]);
        let width = [0.0, 1.0, 3.0, 32.0, 32.05, 32.1, 33.0, 64.0, -5.0][rng.below(9)];
        let height = [0.0, 36.0, 53.9, 54.0, 56.0, 88.0][rng.below(6)];
        let sizes = [width, [0.0, width][rng.below(2)], height];
        let maxs = std::array::from_fn(|i| mins[i] + sizes[i]);
        let [c, rust] = [c_Mod_Q1BSP_TraceBox, Mod_Q1BSP_TraceBox].map(|f| {
            let mut trace = old();
            f(
                model,
                null(),
                null(),
                &mut trace,
                &start,
                &mins,
                &maxs,
                &end,
                solid,
                skipped,
                materials,
            );
            trace
        });
        assert_eq!(text(&c), text(&rust), "{start:?} {end:?} {mins:?} {maxs:?}");
        counts.add(3, &c);
        let [c, rust] = [c_Mod_Q1BSP_RoundUpToHullSize, Mod_Q1BSP_RoundUpToHullSize].map(|f| {
            let mut out = [[5.0; 3]; 2];
            let [low, high] = &mut out;
            f(model, &mins, &maxs, low, high);
            out
        });
        assert_eq!(c, rust, "{mins:?} {maxs:?}");

        let functions = [c_Mod_Q1BSP_PointSuperContents, Mod_Q1BSP_PointSuperContents];
        let [c, rust] = functions.map(|f| f(model, 0, &start));
        assert_eq!(c, rust);
        *counts.contents.entry(c).or_default() += 1;

        // Also around the origin, which counts as the end of most traces.
        let away = [0.0, 0.5, 30.0][rng.below(3)];
        let center = [end, [0.2; 3]][rng.below(2)];
        let (low, high) = (center.map(|x| x - away), center.map(|x| x + away));
        let functions = [c_Mod_Q1BSP_TraceLineOfSight, Mod_Q1BSP_TraceLineOfSight];
        let [c, rust] = functions.map(|f| f(model, &start, &end, &low, &high));
        assert_eq!(c, rust);
        counts.views[usize::from(c)] += 1;

        // Some of them above a surface.
        let place = match rng.below(3) {
            0 => start,
            _ => {
                let corner = rng.below(map.vertices.len().max(1));
                let corners = map.vertices.get(corner..).unwrap_or_default();
                let mut place = [0.0; 3];
                for corner in corners.iter().take(3) {
                    place = std::array::from_fn(|i| place[i] + corner[i] / 3.0);
                }
                place[2] += rng.signed().abs() as f32 * 9.0;
                place
            }
        };
        let before = [(); 3].map(|()| [(); 3].map(|()| rng.signed() as f32));
        let [c, rust] = [c_Mod_BSP_LightPoint, Mod_BSP_LightPoint].map(|f| {
            let [mut a, mut b, mut c] = before;
            f(model, &place, &mut a, &mut b, &mut c);
            [a, b, c].map(bits)
        });
        assert_eq!(c, rust, "{place:?}");
        counts.light[usize::from(c[0] != bits(before[0]))] += 1;
    }
}

fn random_options(rng: &mut Rng) -> Options {
    Options {
        size: [30.0, 200.0, 2000.0][rng.below(3)],
        nodes: [1, 1 + rng.below(20), 1 + rng.below(400)][rng.below(3)],
        deep: false,
        slanted: [0, 3, 8][rng.below(3)],
        clusters: 1,
        surfaces: 0,
    }
}

#[test]
fn maps_match() {
    let _engine = engine();
    let mut rng = Rng(254);
    let mut counts = Counts::default();
    let rounds = if cfg!(debug_assertions) { 300 } else { 4000 };
    for _ in 0..rounds {
        let options = random_options(&mut rng);
        let mut map = Hulls::new(&mut rng, &options);
        let cutoff = [3.0, 0.0, 32.0, 100.0][rng.below(8) % 5 % 4];
        set(
            (rng.below(4) != 0).into(),
            cutoff,
            (rng.below(4) == 0).into(),
        );
        for _ in 0..80 {
            compare(&mut rng, &mut map, options.size, &mut counts);
        }
    }
    println!("{counts:?}");
    let least = rounds / 4;
    let all = counts.traces[1..].iter().flatten().chain(&counts.views);
    assert!(all.chain(&counts.light).all(|&count| count > least));
    assert!(counts.traces[0][4] > least && counts.textures > least);
    assert!(counts.contents.len() == 6 && counts.contents.values().all(|&count| count > least));
}

#[test]
fn deep_trees_match() {
    let _engine = engine();
    let mut rng = Rng(255);
    let mut counts = Counts::default();
    for nodes in [1000, 1500, 2000] {
        for _ in 0..8 {
            let options = Options {
                size: 2.0,
                nodes,
                deep: true,
                slanted: 0,
                clusters: 1,
                surfaces: 0,
            };
            let mut map = Hulls::new(&mut rng, &options);
            for _ in 0..40 {
                compare(&mut rng, &mut map, 2.0, &mut counts);
            }
        }
    }
    println!("{counts:?}");
}

/// The light at a point, for both versions. The first color is what they add to.
unsafe fn lights(model: *mut Model, place: Vec3) -> [[[u32; 3]; 3]; 2] {
    [c_Mod_BSP_LightPoint, Mod_BSP_LightPoint].map(|f| {
        let [mut a, mut b, mut c] = [[0.0; 3]; 3];
        // SAFETY: the caller has a complete model.
        unsafe { f(model, &place, &mut a, &mut b, &mut c) };
        [a, b, c].map(bits)
    })
}

/// Light that is below many planes, which are all inside of each other.
#[test]
fn deep_light_matches() {
    let _engine = engine();
    let mut rng = Rng(258);
    let mut found = 0;
    for _ in 0..40 {
        let options = Options {
            size: 2.0,
            nodes: 2000,
            deep: true,
            slanted: 0,
            clusters: 1,
            surfaces: 0,
        };
        let mut map = Hulls::new(&mut rng, &options);
        let model = map.model();
        // SAFETY: the model is complete, and nothing else uses it.
        unsafe {
            (*model).quake1.hulls[0].first_node = 0;
            let mut node = (*model).brush.nodes.cast_mut();
            let (mut low, mut high) = (-1000.0_f32, 1000.0_f32);
            for i in 0..options.nodes {
                let from_front = !(*(*node).children[0]).place.plane.is_null();
                let dist = if from_front {
                    low + (high - low) * 0.002
                } else {
                    high - (high - low) * 0.002
                };
                let plane = &mut *(*node).place.plane.cast_mut().cast::<MapPlane>();
                plane.plane.normal = [0.0, 0.0, 1.0];
                plane.plane.dist = dist;
                plane.axis = 2;
                if i < options.nodes - 300 {
                    (*node).surface_count = 0;
                }
                if from_front {
                    low = dist;
                } else {
                    high = dist;
                }
                node = (*node).children[usize::from(!from_front)].cast_mut();
            }
            for _ in 0..50 {
                let [x, y] = [(); 2].map(|()| (rng.signed() * 4.0) as f32);
                let [c, rust] = lights(model, [x, y, 1500.0]);
                assert_eq!(c, rust, "{x} {y}");
                found += usize::from(c[0] != [0; 3]);
            }
        }
    }
    assert!(found > 100, "{found}");
}

/// The last place that a picture has, and the first that it doesn't have.
#[test]
fn edges_of_light_match() {
    let _engine = engine();
    let mut rng = Rng(259);
    let mut counts = [0; 2];
    while counts[1] < 2000 {
        let options = Options {
            size: 30.0,
            nodes: 1,
            deep: false,
            slanted: 0,
            clusters: 1,
            surfaces: 0,
        };
        let mut map = Hulls::new(&mut rng, &options);
        let model = map.model();
        // SAFETY: the model is complete, and nothing else uses it.
        unsafe {
            (*model).quake1.hulls[0].first_node = 0;
            let count = usize::try_from((*model).surface_count).unwrap();
            for i in 0..count {
                let Some(light) = (*(*model).surfaces.add(i)).lightmap.as_ref() else {
                    continue;
                };
                (*light.texinfo.cast_mut()).axes = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]];
                let place = |i: usize, by| (light.texture_mins[i] + light.extents[i] + by) as f32;
                for (x, y) in [(15, 0), (16, 0), (0, 15), (0, 16), (17, 17)] {
                    let place = [place(0, x), place(1, y), 100.0];
                    let [c, rust] = lights(model, place);
                    assert_eq!(c, rust, "{place:?}");
                    counts[usize::from(c[0] != [0; 3])] += 1;
                }
            }
        }
    }
    assert!(counts[0] > 1000, "{counts:?}");
}

/// Ways so short that a box doesn't move, though the way ends somewhere else.
#[test]
fn short_ways_match() {
    let _engine = engine();
    let mut rng = Rng(260);
    let mut counts = [0; 2];
    for _ in 0..500 {
        let options = random_options(&mut rng);
        let mut map = Hulls::new(&mut rng, &options);
        let model = map.model();
        for _ in 0..40 {
            let mut start = point(&mut rng, &map, 1.0);
            let by = [1e-5, 1e-20, 1e-30, 1e-44][rng.below(4)];
            let mut end = start;
            let axis = rng.below(3);
            // Far from 0, there is nothing so small.
            start[axis] = 0.0;
            end[axis] = by * [1.0, -1.0][rng.below(2)];
            let (mins, maxs) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
            // SAFETY: the model is complete.
            unsafe {
                let [c, rust] = [c_Mod_Q1BSP_TraceLine, Mod_Q1BSP_TraceLine].map(|f| {
                    let mut trace = old();
                    f(model, null(), null(), &mut trace, &start, &end, -1, 0, 0);
                    trace
                });
                assert_eq!(text(&c), text(&rust), "{start:?} {end:?}");
                let [c, rust] = [c_Mod_Q1BSP_TraceBox, Mod_Q1BSP_TraceBox].map(|f| {
                    let mut trace = old();
                    f(
                        model,
                        null(),
                        null(),
                        &mut trace,
                        &start,
                        &mins,
                        &maxs,
                        &end,
                        -1,
                        0,
                        0,
                    );
                    trace
                });
                assert_eq!(text(&c), text(&rust), "{start:?} {end:?}");
                counts[usize::from(c.hit_texture.is_some())] += 1;
            }
        }
    }
    // Only those that move say what they hit.
    assert!(counts.iter().all(|&count| count > 1000), "{counts:?}");
}

#[test]
fn contents_match() {
    let mut rng = Rng(256);
    let mut check = |x: c_int| {
        assert_eq!(
            // SAFETY: only numbers.
            unsafe {
                [
                    c_Mod_Q1BSP_SuperContentsFromNativeContents(x),
                    c_Mod_Q1BSP_NativeContentsFromSuperContents(x),
                ]
            },
            [
                Mod_Q1BSP_SuperContentsFromNativeContents(x),
                Mod_Q1BSP_NativeContentsFromSuperContents(x),
            ]
        );
    };
    (-40..5000).for_each(&mut check);
    (0..100_000).for_each(|_| check(rng.bits() as c_int));
}

#[test]
fn boxes_match() {
    let _engine = engine();
    let mut rng = Rng(257);
    // SAFETY: only numbers and pointers.
    let texture: Texture = unsafe { zeroed() };
    let mut counts = Counts::default();
    let rounds = if cfg!(debug_assertions) {
        30_000
    } else {
        400_000
    };
    for _ in 0..rounds {
        let mut any = |reach: f64| -> Vec3 {
            let round = rng.below(2) == 0;
            [(); 3].map(|()| {
                let x = (rng.signed() * reach) as f32;
                match rng.below(400) {
                    0 => [f32::NAN, f32::INFINITY, -0.0, 1e30][rng.below(4)],
                    _ if round => x.round(),
                    _ => x,
                }
            })
        };
        let larger = |low: Vec3, by: Vec3| std::array::from_fn(|i| low[i] + by[i].abs());
        let (cmins, mins, start, end) = (any(20.0), any(8.0), any(60.0), any(60.0));
        let cmaxs = larger(cmins, any(40.0));
        let maxs = larger(mins, any(16.0));
        let contents = [1, 0x20, 0x1000, 0][rng.below(4)];
        let solid = [1, 0x21, -1, 0x20][rng.below(4)];
        let skipped = [0, 0, 0, 0x20, 1][rng.below(5)];
        let materials = [0, 0, 1][rng.below(3)];
        let hit: Hit = [None, Some(NonNull::from(&texture))][rng.below(2)];
        let flags = rng.below(100) as c_int;
        // SAFETY: all of these are only values.
        unsafe {
            let [c, rust] = [c_Collision_ClipTrace_Box, Collision_ClipTrace_Box].map(|f| {
                let mut trace = old();
                f(
                    &mut trace, &cmins, &cmaxs, &start, &mins, &maxs, &end, solid, skipped,
                    materials, contents, flags, hit,
                );
                trace
            });
            assert_eq!(
                text(&c),
                text(&rust),
                "{cmins:?} {cmaxs:?} {start:?} {end:?}"
            );
            counts.add(1, &c);
            let [c, rust] = [c_Collision_ClipTrace_Point, Collision_ClipTrace_Point].map(|f| {
                let mut trace = old();
                f(
                    &mut trace, &cmins, &cmaxs, &start, solid, skipped, materials, contents, flags,
                    hit,
                );
                trace
            });
            assert_eq!(text(&c), text(&rust), "{cmins:?} {cmaxs:?} {start:?}");
            counts.add(0, &c);
        }
    }
    println!("{counts:?}");
    assert!(counts.traces[1][..4].iter().all(|&count| count > 1000));
    assert!(counts.traces[0][3] > 100);
}
