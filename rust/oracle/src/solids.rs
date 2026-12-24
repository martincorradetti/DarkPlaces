//! Random models that things can collide with, as the engine has them in memory after
//! loading.

use core::ffi::{c_int, c_void};
use core::mem::zeroed;
use core::ptr::{NonNull, null_mut};

use dp_collision::brush::Face;
use dp_ffi::collision::{ColBrush, Surface};
use dp_ffi::model::{Bih, MapBrush, Model, Texture};
use dp_geometry::bih::{Leaf, Node};
use dp_geometry::polygon::Plane;
use dp_math::vector::{Vec3, normalize_once};

use crate::Rng;
use crate::bih::c_BIH_Build;
use crate::collision::c_Collision_NewBrushFromPlanes;
use crate::portals::oracle_model_size;

unsafe extern "C" {
    fn oracle_pool() -> *mut c_void;
    fn free(memory: *mut c_void);
    fn oracle_console(length: *mut usize) -> *const u8;
}

/// What a leaf of a tree is for, see `bih.h`.
pub const BRUSH: i32 = 4;
/// A triangle that is only for collisions.
pub const CURVE: i32 = 5;
/// A visible triangle.
pub const TRIANGLE: i32 = 6;

/// How a model is made.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// How far things are from the origin, at most.
    pub size: f64,
    /// How many brushes there are.
    pub brushes: usize,
    /// How many triangles there are of each kind.
    pub triangles: [usize; 2],
    /// Whether some things are twice in the same place, some triangles have no area, and
    /// brushes have all kinds of shapes.
    pub odd: bool,
}

/// A model. It refers to everything else, which has to stay where it is.
pub struct Solids {
    memory: Vec<u128>,
    textures: Box<[Texture; 8]>,
    brushes: Vec<MapBrush>,
    /// For curves and for what is visible.
    vertices: [Vec<Vec3>; 2],
    elements: [Vec<[c_int; 3]>; 2],
    /// For collisions and for what is visible.
    trees: [(Vec<Leaf>, Vec<Node>); 2],
}

/// A number near another one, often without a fraction.
fn near(rng: &mut Rng, x: f64, size: f64) -> f32 {
    let x = x + rng.signed() * size;
    (if rng.below(2) == 0 { x.round() } else { x }) as f32
}

/// The planes around a brush at a place: a box, and some that cut its corners off.
fn planes(rng: &mut Rng, options: &Options, textures: &[Texture; 8]) -> Vec<Face<Surface>> {
    let at = [(); 3].map(|()| near(rng, 0.0, options.size));
    let texture = Some(NonNull::from(&textures[rng.below(8)]));
    let mut faces = Vec::new();
    let mut add = |normal: Vec3, dist: f32, texture: Surface| {
        let [x, y, z] = [0, 1, 2].map(|i| normal[i] * at[i]);
        faces.push(Face {
            texture,
            surface_flags: faces.len() as i32,
            plane: Plane {
                normal,
                dist: dist + x + y + z,
            },
        });
    };
    for i in 0..6 {
        let mut normal = [0.0; 3];
        normal[i / 2] = if i % 2 == 0 { 1.0 } else { -1.0 };
        let size = [4.0, 32.0, 128.0][rng.below(3)];
        let dist = near(rng, 1.1 * size, size);
        add(normal, dist, texture);
    }
    if options.odd || rng.below(3) == 0 {
        for _ in 0..rng.below(6) {
            let normal = [(); 3].map(|()| rng.signed() as f32);
            let normal = match rng.below(2) {
                0 => normal,
                _ => normal.map(|x| if x < 0.0 { -1.0 } else { 1.0 }),
            };
            let other = Some(NonNull::from(&textures[rng.below(8)]));
            add(normalize_once(normal), 32.0, other);
        }
    }
    faces
}

fn triangles(rng: &mut Rng, options: &Options, count: usize) -> (Vec<Vec3>, Vec<[c_int; 3]>) {
    let (mut vertices, mut elements) = (Vec::new(), Vec::new());
    while elements.len() < count {
        let at = [(); 3].map(|()| rng.signed() * options.size);
        let first = vertices.len();
        let size = [8.0, 60.0][rng.below(2)];
        for _ in 0..5 {
            vertices.push(at.map(|x| near(rng, x, size)));
        }
        for _ in 0..3 {
            let mut corners = [(); 3].map(|()| (first + rng.below(5)) as c_int);
            if !options.odd && corners[0] == corners[1] {
                corners = [0, 1, 2].map(|i| (first + i) as c_int);
            }
            elements.push(corners);
        }
    }
    elements.truncate(count);
    (vertices, elements)
}

impl Solids {
    /// Makes a model with everything that `options` asks for.
    pub fn new(rng: &mut Rng, options: &Options) -> Self {
        // SAFETY: all zeros are valid.
        let mut textures: Box<[Texture; 8]> = Box::new(unsafe { zeroed() });
        for (i, texture) in textures.iter_mut().enumerate() {
            // Solid, opaque, or both, and some materials that light goes through.
            texture.contents = [0x1001, 0x1001, 1, 0x1000, 0x1002, 0x1003, 2, 1][i];
            texture.surface_flags = i as c_int + 100;
            texture.material = [0x40, 0x40, 0x40, 0x40, 0x10, 0x800, 0x80, 0x1000][i];
        }

        let mut brushes: Vec<MapBrush> = Vec::new();
        let mut same = Vec::new();
        while brushes.len() < options.brushes {
            if same.is_empty() || !options.odd || rng.below(5) > 0 {
                same = planes(rng, options, &textures);
            } else {
                let texture = Some(NonNull::from(&textures[rng.below(8)]));
                same.iter_mut().for_each(|face| face.texture = texture);
            }
            // SAFETY: the planes are there, and the pool can be anything. A brush is only
            // numbers and pointers.
            unsafe {
                let brush = c_Collision_NewBrushFromPlanes(
                    oracle_pool(),
                    same.len() as c_int,
                    same.as_ptr(),
                    textures[rng.below(8)].contents,
                    rng.below(9) as c_int,
                    same[0].texture,
                    rng.below(2) as c_int,
                );
                if !brush.is_null() && (*brush).numpoints > 0 {
                    let mut entry: MapBrush = zeroed();
                    entry.brush = brush.cast();
                    brushes.push(entry);
                } else {
                    free(brush.cast());
                    same.clear();
                }
                // Planes that don't touch their brush cause messages.
                oracle_console(&mut 0);
            }
        }
        let meshes = options
            .triangles
            .map(|count| triangles(rng, options, count));
        let [curves, visible] = meshes;

        // As in `Mod_MakeCollisionBIH`.
        let leafs = |rng: &mut Rng, kind, (vertices, elements): &(Vec<Vec3>, Vec<[c_int; 3]>)| {
            let leaf = |(i, corners): (usize, &[c_int; 3])| {
                let corners = corners.map(|i| vertices[i as usize]);
                let edge = |pick: fn(f32, f32) -> f32, more: f32| -> Vec3 {
                    core::array::from_fn(|i| {
                        pick(corners[0][i], pick(corners[1][i], corners[2][i])) + more
                    })
                };
                Leaf {
                    kind,
                    mins: edge(f32::min, -1.0),
                    maxs: edge(f32::max, 1.0),
                    texture: rng.below(8) as i32,
                    surface: 0,
                    item: i as i32,
                }
            };
            elements.iter().enumerate().map(leaf).collect::<Vec<_>>()
        };
        let visible_leafs = leafs(rng, TRIANGLE, &visible);
        let mut solid_leafs = visible_leafs.clone();
        solid_leafs.truncate(rng.below(visible_leafs.len() + 1));
        for (i, brush) in brushes.iter().enumerate() {
            // SAFETY: a complete brush.
            let (mins, maxs) = unsafe {
                let brush = brush.brush.cast::<ColBrush>();
                ((*brush).mins, (*brush).maxs)
            };
            solid_leafs.push(Leaf {
                kind: BRUSH,
                mins,
                maxs,
                texture: 0,
                surface: -1,
                item: i as i32,
            });
        }
        solid_leafs.extend(leafs(rng, CURVE, &curves));

        // SAFETY: always valid.
        let size = unsafe { oracle_model_size() };
        let mut solids = Self {
            memory: vec![0; size.div_ceil(16)],
            textures,
            brushes,
            vertices: [curves.0, visible.0],
            elements: [curves.1, visible.1],
            trees: [(solid_leafs, Vec::new()), (visible_leafs, Vec::new())],
        };
        let model = solids.model();
        // SAFETY: there is room for a model, for which all zeros are valid.
        let model = unsafe { &mut *model };
        model.texture_count = solids.textures.len() as c_int;
        model.texture_list = solids.textures.as_ptr();
        model.mesh.triangle_count = solids.elements[1].len() as c_int;
        model.mesh.elements = solids.elements[1].as_ptr();
        model.mesh.vertex_count = solids.vertices[1].len() as c_int;
        model.mesh.vertices = solids.vertices[1].as_ptr();
        model.brush.collision_elements = solids.elements[0].as_ptr();
        model.brush.collision_vertices = solids.vertices[0].as_ptr();
        model.brush.brush_count = solids.brushes.len() as c_int;
        model.brush.brushes = solids.brushes.as_ptr();
        for (tree, (leafs, nodes)) in [&mut model.collision_tree, &mut model.render_tree]
            .into_iter()
            .zip(&mut solids.trees)
        {
            build(tree, leafs, nodes);
        }
        solids
    }

    /// The model.
    pub fn model(&mut self) -> *mut Model {
        self.memory.as_mut_ptr().cast()
    }

    /// Replaces the tree for collisions with another for the same leafs.
    pub fn set_tree(&mut self, nodes: Vec<Node>) {
        self.trees[0].1 = nodes;
        let nodes = &self.trees[0].1;
        let (count, nodes) = (nodes.len() as c_int, nodes.as_ptr());
        // SAFETY: a complete model.
        unsafe {
            let tree = &mut (*self.model()).collision_tree;
            tree.nodes = nodes;
            tree.node_count = count;
        }
    }

    /// Takes the trees away, as in a model that is empty.
    pub fn remove_trees(&mut self) {
        let model = self.model();
        // SAFETY: a complete model.
        unsafe {
            (*model).collision_tree.nodes = null_mut();
            (*model).render_tree.nodes = null_mut();
        }
    }

    /// The leafs of the tree for collisions.
    pub fn leafs(&self) -> &[Leaf] {
        &self.trees[0].0
    }

    /// The brushes.
    pub fn brushes(&self) -> impl Iterator<Item = *const ColBrush> {
        self.brushes.iter().map(|brush| brush.brush.cast())
    }
}

impl Drop for Solids {
    fn drop(&mut self) {
        for brush in &self.brushes {
            // SAFETY: allocated by the test's memory functions, and not used anymore.
            unsafe { free(brush.brush.cast_mut().cast()) };
        }
    }
}

/// Builds a tree. Without leafs there is none.
fn build(tree: &mut Bih, leafs: &mut [Leaf], nodes: &mut Vec<Node>) {
    if leafs.is_empty() {
        return;
    }
    let count = leafs.len() as c_int;
    nodes.resize(leafs.len() + 1, Node::default());
    let (mut order, mut scratch) = (vec![0; leafs.len()], vec![0; leafs.len()]);
    // SAFETY: all of them have enough space. Both types describe `bih_t`.
    let result = unsafe {
        c_BIH_Build(
            core::ptr::from_mut(tree).cast(),
            count,
            leafs.as_mut_ptr(),
            count + 1,
            nodes.as_mut_ptr(),
            order.as_mut_ptr(),
            scratch.as_mut_ptr(),
        )
    };
    assert_eq!(result, 0);
}
