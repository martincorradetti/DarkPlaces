//! Random maps that are divided by planes, for finding places in them, as the engine has
//! them in memory after loading.

use core::ffi::c_int;
use core::mem::zeroed;

use dp_ffi::model::{Leaf, MapPlane, Model, Node, Surface, Texture};
use dp_math::plane::Plane;
use dp_math::vector::{Vec3, normalize_once};
use dp_render::light_grid::Sample;

use crate::Rng;
use crate::portals::oracle_model_size;

/// How a map is made.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// How far things are from the origin, at most.
    pub size: f64,
    /// How many planes divide it.
    pub nodes: usize,
    /// Whether each plane only cuts off one leaf, so that the tree is as deep as possible.
    /// All planes are close to the origin then.
    pub deep: bool,
    /// How many of 8 planes aren't along an axis.
    pub slanted: usize,
    /// How many clusters of leafs there are.
    pub clusters: usize,
    /// How many visible surfaces there are.
    pub surfaces: usize,
}

/// A map. The model refers to everything else, which has to stay where it is.
pub struct Places {
    memory: Vec<u128>,
    /// The planes of the nodes.
    pub planes: Vec<MapPlane>,
    /// The tree.
    pub nodes: Vec<Node>,
    /// The leafs.
    pub leafs: Vec<Leaf>,
    clusters: Vec<u8>,
    textures: Box<[Texture; 4]>,
    /// The visible surfaces.
    pub surfaces: Vec<Surface>,
    leaf_surfaces: Vec<c_int>,
    elements: Vec<[c_int; 3]>,
    vertices: Vec<Vec3>,
    samples: Vec<Sample>,
}

/// A place in a box, half of them without fractions.
fn within(rng: &mut Rng, [mins, maxs]: [Vec3; 2]) -> Vec3 {
    let round = rng.below(2) == 0;
    core::array::from_fn(|i| {
        let x = mins[i] + (maxs[i] - mins[i]) * ((rng.signed() + 1.0) / 2.0) as f32;
        if round { x.round() } else { x }
    })
}

/// What a node has on one side: the number of another one, or of a leaf.
#[derive(Clone, Copy)]
enum Child {
    Node(usize),
    Leaf(usize),
}

impl Places {
    /// Divides a part of the map with this many planes.
    fn divide(
        &mut self,
        rng: &mut Rng,
        area: [Vec3; 2],
        count: usize,
        options: &Options,
        children: &mut Vec<[Child; 2]>,
    ) -> Child {
        if count == 0 {
            return Child::Leaf(self.new_leaf(rng, options));
        }
        let at = within(rng, area);
        let mut plane = Plane::default();
        let (mut front, mut back) = (area, area);
        if rng.below(8) < options.slanted {
            plane.normal = normalize_once([(); 3].map(|()| rng.signed() as f32));
        } else {
            let axis = rng.below(3);
            plane.normal[axis] = 1.0;
            front[0][axis] = at[axis];
            back[1][axis] = at[axis];
        }
        plane.dist = dp_math::vector::dot(at, plane.normal);
        let index = self.new_node(plane);
        children.push([Child::Leaf(0); 2]);
        let rest = count - 1;
        let in_front = rng.below(rest + 1);
        children[index] = [
            self.divide(rng, front, in_front, options, children),
            self.divide(rng, back, rest - in_front, options, children),
        ];
        Child::Node(index)
    }

    fn new_node(&mut self, mut plane: Plane) -> usize {
        plane.classify();
        self.planes.push(MapPlane {
            plane: dp_geometry::polygon::Plane {
                normal: plane.normal,
                dist: plane.dist,
            },
            axis: plane.axis,
            signs: plane.signs,
        });
        // SAFETY: only numbers and pointers.
        self.nodes.push(unsafe { zeroed() });
        self.nodes.len() - 1
    }

    fn new_leaf(&mut self, rng: &mut Rng, options: &Options) -> usize {
        // SAFETY: only numbers and pointers.
        let mut leaf: Leaf = unsafe { zeroed() };
        leaf.cluster = match rng.below(6) {
            0 => -1,
            _ => rng.below(options.clusters) as c_int,
        };
        leaf.ambient_sounds = [(); 4].map(|()| rng.below(256) as u8);
        self.leafs.push(leaf);
        self.leafs.len() - 1
    }

    /// Makes a map.
    pub fn new(rng: &mut Rng, options: &Options) -> Self {
        // SAFETY: always valid.
        let size = unsafe { oracle_model_size() };
        let mut map = Self {
            memory: vec![0; size.div_ceil(16)],
            planes: Vec::new(),
            nodes: Vec::new(),
            leafs: Vec::new(),
            clusters: Vec::new(),
            // SAFETY: only numbers and pointers.
            textures: Box::new(unsafe { zeroed() }),
            surfaces: Vec::new(),
            leaf_surfaces: Vec::new(),
            elements: Vec::new(),
            vertices: Vec::new(),
            samples: Vec::new(),
        };
        let reach = options.size as f32;
        let area = [[-reach; 3], [reach; 3]];
        let mut children = Vec::new();
        if options.deep {
            let side = rng.below(2);
            for i in 0..options.nodes {
                let mut plane = Plane::default();
                plane.normal[rng.below(3)] = 1.0;
                plane.dist = rng.signed() as f32;
                map.new_node(plane);
                let mut both = [Child::Leaf(map.new_leaf(rng, options)); 2];
                both[side] = if i + 1 < options.nodes {
                    Child::Node(i + 1)
                } else {
                    Child::Leaf(map.new_leaf(rng, options))
                };
                children.push(both);
            }
        } else {
            map.divide(rng, area, options.nodes, options, &mut children);
        }
        map.make_surfaces(rng, area, options);

        let model = map.model();
        let nodes = map.nodes.as_ptr();
        for (i, both) in children.into_iter().enumerate() {
            map.nodes[i].place.plane = &raw const map.planes[i];
            map.nodes[i].children = both.map(|child| match child {
                Child::Node(i) => nodes.wrapping_add(i),
                Child::Leaf(i) => (&raw const map.leafs[i]).cast(),
            });
        }
        // Sometimes more than necessary.
        let bytes = options.clusters.div_ceil(8) + rng.below(3);
        let density = rng.below(4);
        map.clusters = rng.bytes(bytes * options.clusters);
        for _ in 0..density {
            map.clusters.iter_mut().for_each(|x| *x &= rng.bits() as u8);
        }

        // SAFETY: there is room for a model, for which all zeros are valid.
        let model = unsafe { &mut *model };
        let brush = &mut model.brush;
        brush.plane_count = map.planes.len() as c_int;
        brush.planes = map.planes.as_ptr();
        brush.node_count = map.nodes.len() as c_int;
        brush.nodes = map.nodes.as_ptr();
        brush.leaf_count = map.leafs.len() as c_int;
        brush.leafs = map.leafs.as_ptr();
        brush.leaf_surface_count = map.leaf_surfaces.len() as c_int;
        brush.leaf_surfaces = map.leaf_surfaces.as_ptr();
        brush.cluster_count = options.clusters as c_int;
        brush.cluster_size = bytes as c_int;
        brush.clusters = map.clusters.as_ptr();
        model.surface_count = map.surfaces.len() as c_int;
        model.surfaces = map.surfaces.as_ptr();
        model.mesh.triangle_count = map.elements.len() as c_int;
        model.mesh.elements = map.elements.as_ptr();
        model.mesh.vertex_count = map.vertices.len() as c_int;
        model.mesh.vertices = map.vertices.as_ptr();

        let light = &mut model.quake3;
        light.light_size = [(); 3].map(|()| 1 + rng.below(6) as c_int);
        let count = light.light_size.iter().product::<c_int>();
        map.samples = (0..count)
            .map(|_| {
                let color = rng.bytes(8);
                Sample {
                    ambient: [color[0], color[1], color[2]],
                    diffuse: [color[3], color[4], color[5]],
                    pitch: color[6],
                    yaw: color[7],
                }
            })
            .collect();
        light.light_count = count;
        light.light_samples = map.samples.as_ptr().cast();
        for axis in 0..3 {
            let scale = light.light_size[axis] as f32 / (2.0 * reach);
            light.light_place[axis][axis] = scale;
            light.light_place[axis][3] = reach * scale - 0.5;
        }
        map
    }

    fn make_surfaces(&mut self, rng: &mut Rng, area: [Vec3; 2], options: &Options) {
        for (texture, contents) in self.textures.iter_mut().zip([1, 0x1001, 0x1000, 2]) {
            texture.contents = contents;
        }
        for _ in 0..options.surfaces {
            // SAFETY: only numbers and pointers.
            let mut surface: Surface = unsafe { zeroed() };
            surface.first_triangle = self.elements.len() as c_int;
            surface.triangle_count = rng.below(5) as c_int;
            surface.texture = match rng.below(12) {
                0 => core::ptr::null(),
                i => &raw const self.textures[[0, 0, 0, 1, 2, 3][i / 2]],
            };
            let at = within(rng, area);
            let first = self.vertices.len();
            let reach = [4.0, 50.0][rng.below(2)];
            let flat = rng.below(4);
            for _ in 0..5 {
                let near = within(rng, [at.map(|x| x - reach), at.map(|x| x + reach)]);
                self.vertices.push(core::array::from_fn(|i| {
                    if i == flat { at[i] } else { near[i] }
                }));
            }
            for _ in 0..surface.triangle_count {
                self.elements
                    .push([(); 3].map(|()| (first + rng.below(5)) as c_int));
            }
            self.surfaces.push(surface);
        }
        if options.surfaces == 0 {
            return;
        }
        let mut starts = Vec::new();
        for leaf in &mut self.leafs {
            starts.push(self.leaf_surfaces.len());
            leaf.surface_count = rng.below(40) as c_int;
            for _ in 0..leaf.surface_count {
                self.leaf_surfaces
                    .push(rng.below(options.surfaces) as c_int);
            }
        }
        for (leaf, start) in self.leafs.iter_mut().zip(starts) {
            leaf.surfaces = self.leaf_surfaces.as_ptr().wrapping_add(start);
        }
    }

    /// The model.
    pub fn model(&mut self) -> *mut Model {
        self.memory.as_mut_ptr().cast()
    }

    /// The corners of all triangles.
    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }
}
