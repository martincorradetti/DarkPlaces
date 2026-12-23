//! `svbsp.c` against its Rust replacement: whole trees are compared, with
//! floats bit for bit.

use std::ffi::{c_int, c_void};
use std::mem::MaybeUninit;

use dp_ffi::svbsp::*;
use dp_geometry::polygon::Vec3;
use dp_geometry::shadow::{Counts, Node};
use dp_oracle::{Rng, svbsp::*};

type Polygon = Vec<Vec3<f32>>;

fn point(rng: &mut Rng, size: f64) -> Vec3<f32> {
    [(); 3].map(|()| (rng.signed() * size) as f32)
}

/// Triangles, boxes, polygons with many sides, points and lines.
fn polygons(rng: &mut Rng) -> Vec<Polygon> {
    let mut result = Vec::new();
    for _ in 0..rng.below(40) {
        let centre = point(rng, 200.0);
        match rng.below(6) {
            0 => {
                // The sides share edges and are parallel to the first planes.
                let half = point(rng, 60.0);
                for axis in 0..3 {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    for sign in [-1.0, 1.0] {
                        let side = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                        result.push(
                            side.map(|(a, b)| {
                                let mut p = centre;
                                p[axis] += sign * half[axis];
                                p[u] += a * half[u];
                                p[v] += b * half[v];
                                p
                            })
                            .to_vec(),
                        );
                    }
                }
            }
            1 => {
                // Sizes up to and over the limit.
                let sides = [8, 30, 62, 63, 64, 65][rng.below(6)];
                let (a, b) = (point(rng, 100.0), point(rng, 100.0));
                result.push(
                    (0..sides)
                        .map(|i| {
                            let angle = i as f32 / sides as f32 * std::f32::consts::TAU;
                            let (sin, cos) = angle.sin_cos();
                            std::array::from_fn(|k| centre[k] + a[k] * cos + b[k] * sin)
                        })
                        .collect(),
                );
            }
            2 => result.push((0..rng.below(3)).map(|_| point(rng, 100.0)).collect()),
            3 => {
                // A coarse grid gives points in line and polygons without area.
                let snapped = |rng: &mut Rng| point(rng, 4.0).map(|v| v.round() * 16.0);
                result.push((0..3).map(|_| snapped(rng)).collect());
            }
            _ => result.push(
                (0..3)
                    .map(|_| {
                        let offset = point(rng, 80.0);
                        std::array::from_fn(|k| centre[k] + offset[k])
                    })
                    .collect(),
            ),
        }
    }
    result
}

type Init = unsafe extern "C" fn(*mut SvBsp, *const f32, c_int, *mut Node);
type Add = unsafe extern "C" fn(
    *mut SvBsp,
    c_int,
    *const f32,
    c_int,
    Option<FragmentCallback>,
    *mut c_void,
    c_int,
) -> c_int;

unsafe extern "C" fn record(
    log: *mut c_void,
    number: c_int,
    _: *mut SvBsp,
    n: c_int,
    points: *const f32,
) {
    // SAFETY: `run` passes a vector, and the engine passes n points.
    let (log, points) = unsafe {
        (
            &mut *log.cast::<Vec<u32>>(),
            std::slice::from_raw_parts(points, 3 * n as usize),
        )
    };
    log.extend([number as u32, n as u32]);
    log.extend(points.iter().map(|v| v.to_bits()));
}

#[derive(Debug, PartialEq)]
struct Outcome {
    returned: Vec<c_int>,
    fragments: Vec<u32>,
    nodes: Vec<([i32; 3], [u32; 4])>,
    ran_out: c_int,
    counts: [Counts; 2],
}

fn run(
    init: Init,
    add: Add,
    origin: &Vec3<f32>,
    polygons: &[(Polygon, bool)],
    max: usize,
) -> Outcome {
    let mut nodes = vec![Node::default(); max];
    let mut fragments = Vec::new();
    let mut tree = MaybeUninit::uninit();
    // SAFETY: there are `max` nodes, and `init` fills in the tree.
    let mut tree: SvBsp = unsafe {
        init(
            tree.as_mut_ptr(),
            origin.as_ptr(),
            max as c_int,
            nodes.as_mut_ptr(),
        );
        tree.assume_init()
    };
    let returned = polygons
        .iter()
        .enumerate()
        .map(|(i, (points, occlude))| {
            // SAFETY: the arguments describe the vectors.
            unsafe {
                add(
                    &mut tree,
                    points.len() as c_int,
                    points.as_ptr().cast(),
                    c_int::from(*occlude) * 5,
                    (i % 2 == 0).then_some(record),
                    (&raw mut fragments).cast(),
                    i as c_int,
                )
            }
        })
        .collect();
    assert_eq!(tree.maxnodes as usize, max);
    assert_eq!(tree.nodes, nodes.as_mut_ptr());
    Outcome {
        returned,
        fragments,
        nodes: nodes[..tree.numnodes as usize]
            .iter()
            .map(|n| {
                (
                    [n.parent, n.children[0], n.children[1]],
                    n.plane.map(f32::to_bits),
                )
            })
            .collect(),
        ran_out: tree.ranoutofnodes,
        counts: [tree.stat_occluders, tree.stat_queries],
    }
}

#[test]
fn trees_match() {
    let mut rng = Rng(11);
    let mut seen = [0; 4];
    let (mut ran_out, mut largest) = (0, 0);
    for case in 0..20_000 {
        let origin = match case % 3 {
            0 => [0.0; 3],
            _ => point(&mut rng, 150.0),
        };
        let mut list: Vec<(Polygon, bool)> = Vec::new();
        for polygon in polygons(&mut rng) {
            let occlude = rng.below(3) > 0;
            // The engine first adds all occluders and then asks about each.
            if rng.below(4) == 0 {
                list.push((polygon.clone(), !occlude));
            }
            list.push((polygon, occlude));
        }
        let max = if case % 5 == 0 {
            3 + rng.below(200)
        } else {
            1 << 14
        };
        let c = run(c_SVBSP_Init, c_SVBSP_AddPolygon, &origin, &list, max);
        let rust = run(SVBSP_Init, SVBSP_AddPolygon, &origin, &list, max);
        assert!(
            rust == c,
            "case {case}: {} polygons, {max} nodes",
            list.len()
        );
        for result in &c.returned {
            seen[*result as usize] += 1;
        }
        ran_out += c.ran_out;
        largest = largest.max(c.nodes.len());
    }
    assert!(seen.iter().all(|&n| n > 5_000), "{seen:?}");
    assert!(ran_out > 500 && largest > 1_000, "{ran_out} {largest}");
}

#[test]
fn a_tree_without_space_ignores_polygons() {
    let triangle = vec![[10.0, 0.0, 0.0], [10.0, 5.0, 0.0], [10.0, 0.0, 5.0]];
    for max in 0..3 {
        let outcome = run(
            SVBSP_Init,
            SVBSP_AddPolygon,
            &[0.0; 3],
            &[(triangle.clone(), true)],
            max,
        );
        assert_eq!((outcome.returned, outcome.ran_out), (vec![0], 1));
    }
}
