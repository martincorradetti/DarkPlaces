//! What makes the search trees of a model, in `model_brush.c`, against its Rust replacement: the
//! same trees, bit for bit, in as much memory.

use std::ffi::c_int;
use std::mem::{offset_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::model::{Bih, MapBrush, Model, Surface, Texture};
use dp_ffi::model_brush_tree::Mod_MakeCollisionBIH;
use dp_geometry::bih::{Leaf, Node};
use dp_oracle::Rng;
use dp_oracle::model_brush_tree::c_Mod_MakeCollisionBIH;
use dp_oracle::model_shared_geometry::oracle_load_geometry;
use dp_oracle::prvm_edict_loader::{oracle_loader_pool, oracle_program_memory};
use dp_oracle::solids::{Options, Solids};

/// All threads use the same loaded model.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything that is in a tree. All numbers that aren't one are the same.
#[derive(Debug, PartialEq)]
struct Tree {
    numbers: [c_int; 5],
    bounds: [[u32; 3]; 2],
    leafs: Vec<([i32; 4], [[u32; 3]; 2])>,
    nodes: Vec<(i32, [[u32; 3]; 2], [i32; 8])>,
}

fn bits(corners: [[f32; 3]; 2]) -> [[u32; 3]; 2] {
    corners.map(|corner| corner.map(|x| if x.is_nan() { u32::MAX } else { x.to_bits() }))
}

/// Makes a tree with one version. Returns what is in it, and the number and size of the blocks of
/// memory that it needs, or nothing if there is no tree.
fn make(solids: &mut Solids, visible: bool, version: usize) -> Option<(Tree, [usize; 2])> {
    let model = solids.model();
    // SAFETY: the model is complete. All zeros are a tree without anything.
    unsafe {
        (*model).pool = oracle_loader_pool(version as c_int);
        oracle_load_geometry(model, false, false);
        let mut bih: Bih = zeroed();
        bih.root = 77;
        let make = [c_Mod_MakeCollisionBIH, Mod_MakeCollisionBIH][version];
        let made = make(model, visible, &mut bih);
        let mut size = 0;
        let count = oracle_program_memory(version as c_int, &mut size, false);
        if made.is_null() {
            assert_eq!((bih.root, bih.leaf_count, count), (77, 0, 0));
            return None;
        }
        assert_eq!(made, &raw mut bih);
        let leafs = std::slice::from_raw_parts(bih.leafs, bih.leaf_count as usize);
        let nodes = std::slice::from_raw_parts(bih.nodes, bih.node_count as usize);
        let tree = Tree {
            numbers: [
                bih.leaf_count,
                bih.node_count,
                bih.root,
                bih.max_nodes,
                bih.error,
            ],
            bounds: bits([bih.bounds.mins, bih.bounds.maxs]),
            leafs: leafs
                .iter()
                .map(|leaf: &Leaf| {
                    let numbers = [leaf.kind, leaf.texture, leaf.surface, leaf.item];
                    (numbers, bits([leaf.mins, leaf.maxs]))
                })
                .collect(),
            nodes: nodes
                .iter()
                .map(|node: &Node| {
                    let mut data = node.data;
                    if node.kind != Node::LIST {
                        // Two of these are places along an axis.
                        for x in &mut data[2..4] {
                            if f32::from_bits(*x as u32).is_nan() {
                                *x = -1;
                            }
                        }
                    }
                    (node.kind, bits([node.mins, node.maxs]), data)
                })
                .collect(),
        };
        oracle_program_memory(version as c_int, &mut 0, true);
        Some((tree, [count, size]))
    }
}

/// Cuts a list into parts of random sizes, some of them empty. Returns where they start.
fn cut(rng: &mut Rng, count: usize, parts: usize) -> Vec<usize> {
    let mut cuts: Vec<usize> = (1..parts).map(|_| rng.below(count + 1)).collect();
    cuts.extend([0, count]);
    cuts.sort_unstable();
    cuts
}

/// Gives a model surfaces that have all of its triangles.
fn surfaces(rng: &mut Rng, solids: &mut Solids, counts: [usize; 2]) -> Vec<Surface> {
    let count = 1 + rng.below(12);
    let [curves, visible] = counts.map(|triangles| cut(rng, triangles, count));
    // SAFETY: the model is complete, with 8 textures.
    let textures = unsafe { (*solids.model()).texture_list };
    let surface = |i: usize| {
        // SAFETY: all zeros are valid.
        let mut surface: Surface = unsafe { zeroed() };
        surface.first_triangle = visible[i] as c_int;
        surface.triangle_count = (visible[i + 1] - visible[i]) as c_int;
        surface.collision = [curves[i] as c_int, (curves[i + 1] - curves[i]) as c_int, 9];
        surface.texture = textures.wrapping_add(rng.below(8));
        surface
    };
    (0..count).map(surface).collect()
}

#[test]
fn layouts_match() {
    let mut c = [0; 8];
    unsafe extern "C" {
        fn oracle_tree_layout(out: *mut usize) -> usize;
    }
    // SAFETY: there is room for them.
    let count = unsafe { oracle_tree_layout(c.as_mut_ptr()) };
    let rust = [
        offset_of!(Model, first_brush),
        offset_of!(Model, brush_count),
        offset_of!(Model, submodel_surfaces),
        offset_of!(MapBrush, texture),
        offset_of!(Surface, collision),
        offset_of!(Texture, base_material),
        offset_of!(Bih, bounds),
        offset_of!(Bih, max_nodes),
    ];
    assert_eq!(c[..count], rust);
}

#[test]
fn trees_match() {
    let _lock = lock();
    let mut rng = Rng(1);
    let (mut none, mut largest) = (0, 0);
    for round in 0..3000 {
        let count = |rng: &mut Rng| match rng.below(4) {
            0 => 0,
            1..=2 => rng.below(20),
            _ => rng.below(300),
        };
        let options = Options {
            size: [50.0, 1000.0][rng.below(2)],
            brushes: count(&mut rng) / 4,
            triangles: [(); 2].map(|()| count(&mut rng)),
            odd: rng.below(2) == 0,
        };
        let mut solids = Solids::new(&mut rng, &options);
        let surfaces = surfaces(&mut rng, &mut solids, options.triangles);
        let model = solids.model();
        // SAFETY: a complete model. The textures and brushes belong to `solids`.
        unsafe {
            let textures = (*model).texture_list.cast_mut();
            for i in 0..8 {
                let collides = rng.below(3) == 0;
                (*textures.add(i)).base_material = c_int::from(collides) | 0x40;
            }
            let brushes = (*model).brush.brushes.cast_mut();
            for i in 0..options.brushes {
                (*brushes.add(i)).texture = textures.add(rng.below(8));
            }
            (*model).surfaces = surfaces.as_ptr();
            (*model).surface_count = surfaces.len() as c_int;
            // A part of the map, or all of it.
            let mut range = |count: usize| {
                let first = rng.below(count + 1);
                match rng.below(3) {
                    0 => [0, count],
                    _ => [first, first + rng.below(count - first + 1)],
                }
                .map(|x| x as c_int)
            };
            (*model).submodel_surfaces = range(surfaces.len());
            let [first, end] = range(options.brushes);
            (*model).first_brush = first;
            (*model).brush_count = end - first;
            // Some vertices are nowhere.
            let vertices = (*model).mesh.vertices.cast_mut();
            let vertex_count = (*model).mesh.vertex_count as usize;
            for _ in 0..if round % 4 == 0 && vertex_count > 0 {
                3
            } else {
                0
            } {
                let numbers = [f32::NAN, f32::INFINITY, -1e30, -0.0];
                (*vertices.add(rng.below(vertex_count)))[rng.below(3)] = numbers[rng.below(4)];
            }
            // A brush without a volume has no shape.
            let missing = match options.brushes {
                0 => null_mut(),
                count => brushes.add(rng.below(count)),
            };
            let mut shape = null();
            if !missing.is_null() {
                std::mem::swap(&mut shape, &mut (*missing).brush);
            }
            for visible in [false, true] {
                let [c, rust] = [0, 1].map(|version| make(&mut solids, visible, version));
                assert_eq!(rust, c, "round {round}, visible: {visible}");
                match c {
                    Some((tree, _)) => largest = largest.max(tree.nodes.len()),
                    None => none += 1,
                }
            }
            if !missing.is_null() {
                (*missing).brush = shape;
            }
        }
    }
    assert!(none > 300 && largest > 100, "{none}, {largest}");
}
