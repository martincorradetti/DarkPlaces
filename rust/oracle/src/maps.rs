//! Random maps, as the engine has them in memory after loading.

use core::ffi::c_int;
use core::ptr;
use std::sync::Once;

use dp_ffi::model::{Leaf, MapPlane, Model, Node, Portal, Surface};
use dp_geometry::polygon::{Plane, Vec3};
use dp_geometry::portals::Bounds;

use crate::Rng;
use crate::mathlib::c_Mathlib_Init;
use crate::portals::oracle_model_size;

/// How large a room is.
const ROOM: f32 = 128.0;

/// A map. The model refers to everything else, which has to stay where it is.
pub struct Map {
    memory: Vec<u128>,
    planes: Vec<MapPlane>,
    nodes: Vec<Node>,
    /// The rooms.
    pub leafs: Vec<Leaf>,
    portals: Vec<Portal>,
    points: Vec<Vec<Vec3<f32>>>,
    /// The visible surfaces.
    pub surfaces: Vec<Surface>,
    leaf_surfaces: Vec<Vec<c_int>>,
    /// Three vertices for each triangle.
    pub elements: Vec<[c_int; 3]>,
    vertices: Vec<Vec3<f32>>,
}

/// How a map is made.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The number of rooms along each axis.
    pub size: [usize; 3],
    /// Whether to turn everything, so that no wall is along an axis.
    pub turned: bool,
    /// The most corners of an opening.
    pub corners: usize,
    /// How many of 8 openings there are.
    pub open: usize,
    /// Whether some openings lead to another room than the one behind them.
    pub confused: bool,
    /// Whether all openings are in the middle of the walls and have the same size.
    pub straight: bool,
}

fn zeroed<T>() -> T {
    // SAFETY: only used for structures of numbers and pointers.
    unsafe { core::mem::zeroed() }
}

fn dot(a: &Vec3<f32>, b: &Vec3<f32>) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

const EMPTY: Bounds = Bounds {
    mins: [f32::MAX; 3],
    maxs: [f32::MIN; 3],
};

fn extend(bounds: &mut Bounds, point: &Vec3<f32>) {
    for (axis, &value) in point.iter().enumerate() {
        bounds.mins[axis] = bounds.mins[axis].min(value);
        bounds.maxs[axis] = bounds.maxs[axis].max(value);
    }
}

fn plane(normal: Vec3<f32>, point: &Vec3<f32>) -> MapPlane {
    let axis = normal.iter().position(|&n| n == 1.0).unwrap_or(3);
    MapPlane {
        plane: Plane {
            normal,
            dist: dot(&normal, point),
        },
        axis: axis as c_int,
        signs: 0,
    }
}

impl Map {
    /// A grid of rooms, with openings in the walls between them, and triangles
    /// anywhere. Rooms with number `n` are at the position that belongs to it.
    pub fn new(rng: &mut Rng, options: Options) -> Self {
        // The C code that uses maps needs a table that is filled at the start.
        static START: Once = Once::new();
        // SAFETY: nothing uses the table before.
        START.call_once(|| unsafe { c_Mathlib_Init() });

        let [width, depth, height] = options.size;
        let count = width * depth * height;
        // The directions along the walls.
        let axes = if options.turned {
            let (a, b) = (rng.signed() as f32 * 3.0, rng.signed() as f32 * 1.5);
            let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
            [
                [ca * cb, sa * cb, -sb],
                [-sa, ca, 0.0],
                [ca * sb, sa * sb, cb],
            ]
        } else {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        };
        let place = |p: Vec3<f32>| -> Vec3<f32> {
            core::array::from_fn(|i| p[0] * axes[0][i] + p[1] * axes[1][i] + p[2] * axes[2][i])
        };
        let corner =
            |n: usize| [n % width, n / width % depth, n / width / depth].map(|n| n as f32 * ROOM);

        let mut map = Self {
            // SAFETY: only returns a number.
            memory: vec![0; unsafe { oracle_model_size() }.div_ceil(16)],
            planes: Vec::with_capacity(count),
            nodes: Vec::with_capacity(count),
            leafs: Vec::with_capacity(count),
            portals: Vec::with_capacity(6 * count),
            points: Vec::new(),
            surfaces: Vec::new(),
            leaf_surfaces: Vec::new(),
            elements: Vec::new(),
            vertices: Vec::new(),
        };

        for n in 0..count {
            let mut leaf: Leaf = zeroed();
            let from = corner(n);
            let mut bounds = EMPTY;
            for i in 0..8 {
                extend(
                    &mut bounds,
                    &place(core::array::from_fn(|axis| {
                        from[axis] + if i >> axis & 1 == 0 { 0.0 } else { ROOM }
                    })),
                );
            }
            leaf.place.bounds = bounds;
            leaf.cluster = if rng.below(16) == 0 { -1 } else { n as c_int };
            map.leafs.push(leaf);
        }

        map.make_triangles(rng, options.size.map(|n| n as f32 * ROOM), place);
        for n in 0..count {
            let list = (0..rng.below(8)).map(|_| rng.below(map.surfaces.len()) as c_int);
            map.leaf_surfaces.push(list.collect());
            map.leafs[n].surface_count = map.leaf_surfaces[n].len() as c_int;
            map.leafs[n].surfaces = map.leaf_surfaces[n].as_ptr();
        }

        // Openings, from both sides.
        let leafs = map.leafs.as_mut_ptr();
        for n in 0..count {
            for (axis, step) in [1, width, width * depth].into_iter().enumerate() {
                let position = [n % width, n / width % depth, n / width / depth];
                if position[axis] + 1 == options.size[axis] || rng.below(8) >= options.open {
                    continue;
                }
                let mut wall = corner(n);
                wall[axis] += ROOM;
                let corners = if options.straight {
                    options.corners
                } else {
                    3 + rng.below(options.corners - 2)
                };
                let large = !options.straight && rng.below(3) == 0;
                let center = if options.straight {
                    [0.0; 2]
                } else {
                    [rng.signed(), rng.signed()]
                };
                let points: Vec<_> = (0..corners)
                    .map(|i| {
                        let (sin, cos) =
                            (i as f32 / corners as f32 * core::f32::consts::TAU).sin_cos();
                        let radius = ROOM * if large { 0.7 } else { 0.25 };
                        let mut point = wall;
                        for (value, (along, center)) in
                            [cos, sin].into_iter().zip([1, 2].into_iter().zip(center))
                        {
                            let offset = value * radius + center as f32 * 24.0;
                            point[(axis + along) % 3] += (ROOM / 2.0 + offset).clamp(0.0, ROOM);
                        }
                        place(point)
                    })
                    .collect();
                let there = n + step;
                for (from, to, forward) in [(n, there, true), (there, n, false)] {
                    let mut points = points.clone();
                    let mut normal = axes[axis];
                    // Clockwise, seen from where the normal points to.
                    if forward {
                        points.reverse();
                    } else {
                        normal = normal.map(|n| -n);
                    }
                    let to = if options.confused && rng.below(6) == 0 {
                        rng.below(count)
                    } else {
                        to
                    };
                    let mut portal: Portal = zeroed();
                    portal.plane = plane(normal, &points[0]);
                    portal.point_count = points.len() as c_int;
                    portal.points = points.as_ptr();
                    map.points.push(points);
                    // SAFETY: both numbers are in the array, and the capacity of the
                    // list is enough for all portals, so none of them moves.
                    unsafe {
                        portal.from = leafs.add(from);
                        portal.to = leafs.add(to);
                        portal.next = (*leafs.add(from)).place.portals;
                        map.portals.push(portal);
                        (*leafs.add(from)).place.portals = map.portals.last().unwrap();
                    }
                }
            }
        }

        let root = map.make_tree([0; 3], options.size, options.size, &|axis, n| {
            let mut point = [0.0; 3];
            point[axis] = n as f32 * ROOM;
            plane(axes[axis], &place(point))
        });

        let model = map.memory.as_mut_ptr().cast::<Model>();
        // SAFETY: there is room for a model, for which all zeros are valid.
        let model = unsafe { &mut *model };
        model.surface_count = map.surfaces.len() as c_int;
        model.surfaces = map.surfaces.as_ptr();
        model.mesh.triangle_count = map.elements.len() as c_int;
        model.mesh.elements = map.elements.as_ptr();
        model.mesh.vertex_count = map.vertices.len() as c_int;
        model.mesh.vertices = map.vertices.as_ptr();
        model.brush.nodes = root;
        model.brush.leaf_count = count as c_int;
        model.brush.leafs = map.leafs.as_ptr();
        map
    }

    /// The map as the engine passes it.
    pub fn model(&self) -> *const Model {
        self.memory.as_ptr().cast()
    }

    fn make_triangles(
        &mut self,
        rng: &mut Rng,
        size: Vec3<f32>,
        place: impl Fn(Vec3<f32>) -> Vec3<f32>,
    ) {
        for _ in 0..1 + rng.below(4 * self.leafs.len()) {
            let mut surface: Surface = zeroed();
            surface.first_triangle = self.elements.len() as c_int;
            surface.triangle_count = rng.below(6) as c_int;
            surface.bounds = EMPTY;
            let center = size.map(|size| (rng.signed() as f32 + 1.0) / 2.0 * size);
            let reach = [16.0, 100.0][rng.below(2)];
            for _ in 0..surface.triangle_count {
                let first = self.vertices.len() as c_int;
                self.elements.push([first, first + 1, first + 2]);
                for _ in 0..3 {
                    let point = place(center.map(|c| c + rng.signed() as f32 * reach));
                    extend(&mut surface.bounds, &point);
                    self.vertices.push(point);
                }
            }
            self.surfaces.push(surface);
        }
    }

    /// Divides a block of rooms until there is only one left.
    fn make_tree(
        &mut self,
        from: [usize; 3],
        size: [usize; 3],
        all: [usize; 3],
        plane: &dyn Fn(usize, usize) -> MapPlane,
    ) -> *const Node {
        let axis = (0..3).max_by_key(|&axis| size[axis]).unwrap();
        if size[axis] == 1 {
            let n = from[0] + all[0] * (from[1] + all[1] * from[2]);
            return (&raw const self.leafs[n]).cast();
        }
        let half = size[axis] / 2;
        let (mut middle, mut behind, mut front) = (from, size, size);
        middle[axis] += half;
        behind[axis] = half;
        front[axis] -= half;
        assert!(self.planes.len() < self.planes.capacity());
        self.planes.push(plane(axis, middle[axis]));
        let mut node: Node = zeroed();
        node.place.plane = ptr::from_ref(self.planes.last().unwrap());
        node.children = [
            self.make_tree(middle, front, all, plane),
            self.make_tree(from, behind, all, plane),
        ];
        assert!(self.nodes.len() < self.nodes.capacity());
        self.nodes.push(node);
        self.nodes.last().unwrap()
    }
}
