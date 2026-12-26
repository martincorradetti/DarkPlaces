//! What completes the tree of a map, in `model_brush.c`, against its Rust replacement: the same
//! parents, contents, openings and boxes, and the same warnings. The trees are like those of the
//! first Quake: all solid space is one leaf, and parts that move have their own nodes.

use std::ffi::{CStr, c_int, c_void};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::model::{Leaf, MapBrush, MapPlane, Model, Node, Portal, Surface, Texture};
use dp_ffi::model_brush_portals::*;
use dp_geometry::polygon::Plane;
use dp_geometry::portals::Bounds;
use dp_oracle::model_brush_portals::*;
use dp_oracle::model_shared_geometry::oracle_load_geometry;
use dp_oracle::model_sprite::oracle_error;
use dp_oracle::prvm_edict_loader::{oracle_loader_pool, oracle_program_memory};
use dp_oracle::{Rng, console};

/// All threads use the same loaded model and settings.
fn engine() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    console();
    guard
}

/// A map with only a tree, and what is in its leafs.
struct Map {
    model: Box<Model>,
    _planes: Vec<MapPlane>,
    nodes: Vec<Node>,
    leafs: Vec<Leaf>,
    _textures: Vec<Texture>,
    _brushes: Vec<MapBrush>,
    _surfaces: Vec<Surface>,
    _lists: Vec<c_int>,
}

/// A place that isn't one yet: a node, or a leaf as a negative number.
type Child = isize;

/// The planes and children of nodes, and the number of leafs.
struct Plan {
    nodes: Vec<([f32; 3], f32, [Child; 2])>,
    leafs: usize,
}

impl Plan {
    /// Divides space until it is solid, or a room.
    fn divide(&mut self, rng: &mut Rng, depth: usize, size: f64, turned: bool) -> Child {
        if depth == 0 || rng.below(9) == 0 {
            if rng.below(4) == 0 {
                return -1;
            }
            self.leafs += 1;
            return -(self.leafs as Child);
        }
        let mut normal = [0.0; 3];
        normal[rng.below(3)] = 1.0;
        if turned {
            let any = std::array::from_fn(|_| rng.signed());
            let [x, y, z]: [f64; 3] = any;
            let length = (x * x + y * y + z * z).sqrt().max(0.01);
            normal = any.map(|x| (x / length) as f32);
        }
        let index = self.nodes.len();
        let distance = match rng.below(10) {
            // Often the same as another one, so that nothing is left between them.
            0 => 0.0,
            _ => (rng.signed() * size) as f32,
        };
        self.nodes.push((normal, distance, [0; 2]));
        let front = self.divide(rng, depth - 1, size, turned);
        let mut back = self.divide(rng, depth - 1, size, turned);
        while front == back {
            back = self.divide(rng, depth - 1, size, turned);
        }
        self.nodes[index].2 = [front, back];
        index as Child
    }

    /// A box around everything, as compilers make it.
    fn enclose(&mut self, size: f32) {
        for axis in 0..3 {
            for (distance, is_far) in [(-size, false), (size, true)] {
                let mut normal = [0.0; 3];
                normal[axis] = 1.0;
                let next = self.nodes.len() as Child + 1;
                let children = if is_far { [-1, next] } else { [next, -1] };
                self.nodes.push((normal, distance, children));
            }
        }
    }
}

/// A part of a model with nothing in it.
fn empty<T>() -> T {
    // SAFETY: all zeros are valid for all structures of models.
    unsafe { zeroed() }
}

fn empty_list<T>(count: usize) -> Vec<T> {
    (0..count).map(|_| empty()).collect()
}

impl Map {
    fn new(rng: &mut Rng, plan: &Plan) -> Self {
        let mut model: Box<Model> = Box::new(empty());
        let planes: Vec<_> = plan
            .nodes
            .iter()
            .map(|&(normal, dist, _)| MapPlane::new(Plane { normal, dist }))
            .collect();
        let mut leafs: Vec<Leaf> = empty_list(plan.leafs);
        let mut textures: Vec<Texture> = empty_list(8);
        for texture in &mut textures {
            texture.contents = 1 << rng.below(20);
        }
        let mut brushes: Vec<MapBrush> = empty_list(10);
        for brush in &mut brushes {
            brush.texture = &textures[rng.below(8)];
        }
        let mut surfaces: Vec<Surface> = empty_list(10);
        for surface in &mut surfaces {
            surface.texture = &textures[rng.below(8)];
            surface.collision[1] = rng.below(3) as c_int / 2;
        }
        let lists: Vec<c_int> = (0..50).map(|_| rng.below(10) as c_int).collect();
        for (i, leaf) in leafs.iter_mut().enumerate() {
            let mut part = || {
                let first = rng.below(48);
                (&raw const lists[first], rng.below(3) as c_int)
            };
            (leaf.surfaces, leaf.surface_count) = part();
            (leaf.brushes, leaf.brush_count) = part();
            leaf.cluster = i as c_int - 1;
            leaf.contents = 77;
            let any = std::array::from_fn(|_| rng.signed() as f32 * 100.0);
            leaf.place.bounds = Bounds {
                mins: any,
                maxs: any.map(|x| x + 9.0),
            };
        }
        let mut nodes: Vec<Node> = empty_list(plan.nodes.len());
        let (first_node, first_leaf) = (nodes.as_ptr(), leafs.as_ptr());
        for (i, (node, plan)) in nodes.iter_mut().zip(&plan.nodes).enumerate() {
            node.place.plane = &planes[i];
            node.children = plan.2.map(|child| match child {
                0.. => first_node.wrapping_add(child as usize),
                _ => first_leaf.wrapping_add((-1 - child) as usize).cast(),
            });
        }
        let brush = &mut model.brush;
        (brush.planes, brush.plane_count) = (planes.as_ptr(), planes.len() as c_int);
        (brush.nodes, brush.node_count) = (nodes.as_ptr(), nodes.len() as c_int);
        (brush.leafs, brush.leaf_count) = (leafs.as_ptr(), leafs.len() as c_int);
        (brush.brushes, brush.brush_count) = (brushes.as_ptr(), 10);
        (model.surfaces, model.surface_count) = (surfaces.as_ptr(), 10);
        Self {
            model,
            _planes: planes,
            nodes,
            leafs,
            _textures: textures,
            _brushes: brushes,
            _surfaces: surfaces,
            _lists: lists,
        }
    }

    /// The number of a node, or that of a leaf as a negative number.
    fn number(&self, node: *const Node) -> isize {
        let distance = |from: usize| node as isize - from as isize;
        if node.is_null() {
            return isize::MIN;
        }
        let of_leafs = distance(self.leafs.as_ptr() as usize);
        if (0..(self.leafs.len() * size_of::<Leaf>()) as isize).contains(&of_leafs) {
            return -1 - of_leafs / size_of::<Leaf>() as isize;
        }
        distance(self.nodes.as_ptr() as usize) / size_of::<Node>() as isize
    }

    /// Everything that the functions change.
    fn describe(&self) -> Vec<Vec<i64>> {
        let brush = &self.model.brush;
        let floats = |Bounds { mins, maxs }: Bounds| {
            let all = mins.into_iter().chain(maxs);
            all.map(|x| i64::from(x.to_bits())).collect::<Vec<_>>()
        };
        let mut all = Vec::new();
        for node in &self.nodes {
            all.push(vec![
                self.number(node.place.parent) as i64,
                node.contents.into(),
            ]);
            all.push(floats(node.place.bounds));
        }
        let portal = |portal: *const Portal| match portal.is_null() {
            true => -1,
            false => (portal as i64 - brush.portals as i64) / size_of::<Portal>() as i64,
        };
        for leaf in &self.leafs {
            all.push(vec![
                self.number(leaf.place.parent) as i64,
                leaf.contents.into(),
                leaf.has_collision_surfaces.into(),
                portal(leaf.place.portals),
            ]);
            all.push(floats(leaf.place.bounds));
        }
        // SAFETY: the lists are null or have this many.
        let (portals, points) = unsafe {
            (
                list_of(brush.portals, brush.portal_count),
                list_of(brush.portal_points, brush.portal_point_count),
            )
        };
        for one in portals {
            let [x, y, z] = one.plane.plane.normal.map(|x| i64::from(x.to_bits()));
            all.push(vec![
                portal(one.next),
                self.number(one.from.cast()) as i64,
                self.number(one.to.cast()) as i64,
                one.point_count.into(),
                (one.points as i64 - brush.portal_points as i64) / 12,
                one.plane.axis.into(),
                one.plane.signs.into(),
                x,
                y,
                z,
                one.plane.plane.dist.to_bits().into(),
            ]);
            all.push(floats(one.bounds));
        }
        let bits = |point: &[f32; 3]| point.map(|x| i64::from(x.to_bits())).to_vec();
        all.extend(points.iter().map(bits));
        all
    }
}

/// # Safety
///
/// The list must be null or have this many.
unsafe fn list_of<'a, T>(list: *const T, count: c_int) -> &'a [T] {
    if list.is_null() || count == 0 {
        return &[];
    }
    // SAFETY: the caller guarantees this.
    unsafe { std::slice::from_raw_parts(list, count as usize) }
}

/// Runs both functions of a version. Returns all that they changed, printed or allocated.
fn run(map: &mut Map, version: usize, roots: &[usize]) -> (Vec<Vec<i64>>, String, usize) {
    let set = [
        c_Mod_BSP_LoadNodes_RecursiveSetParent,
        Mod_BSP_LoadNodes_RecursiveSetParent,
    ][version];
    let make = [
        c_Mod_BSP_MakePortals as unsafe extern "C" fn(),
        Mod_BSP_MakePortals,
    ][version];
    let model = &raw mut *map.model;
    // SAFETY: the model has everything that these need.
    unsafe {
        oracle_load_geometry(model, false, false);
        (*model).pool = oracle_loader_pool(version as c_int);
        let nodes = map.nodes.as_mut_ptr();
        for &root in roots {
            set(nodes.add(root), null_mut());
        }
        (*model).quake1.hulls[0].first_node = roots[0] as c_int;
        let failed = oracle_run_loader(make, model);
        let mut messages = String::from_utf8_lossy(&console()).into_owned();
        if failed {
            messages += &CStr::from_ptr(oracle_error()).to_string_lossy();
        }
        let mut size = 0;
        oracle_program_memory(version as c_int, &mut size, false);
        let result = (map.describe(), messages, size);
        oracle_program_memory(version as c_int, &mut 0, true);
        result
    }
}

#[test]
fn trees_match() {
    let _engine = engine();
    let mut rng = Rng(1);
    let (mut portals, mut warnings) = (0, 0);
    for round in 0..1500 {
        // SAFETY: a setting that both versions share.
        unsafe {
            let setting: *mut c_void = (&raw mut mod_recalculatenodeboxes).cast();
            dp_oracle::model_sprite::oracle_change_setting(setting, (round % 3 / 2) ^ 1);
        }
        let mut plan = Plan {
            nodes: Vec::new(),
            leafs: 1,
        };
        let size = [30.0, 500.0][rng.below(2)];
        if rng.below(4) > 0 {
            plan.enclose(size as f32 * 1.1);
        }
        let depth = 1 + rng.below(9);
        let turned = rng.below(3) == 0;
        let mut roots = vec![0];
        while plan.divide(&mut rng, depth, size, turned) < 0 {}
        if plan.nodes[0].2 == [0; 2] {
            continue;
        }
        // Parts that move.
        for _ in 0..rng.below(3) {
            let root = plan.divide(&mut rng, 3, size, turned);
            roots.extend(usize::try_from(root));
        }
        let seed = rng.bits();
        let [c, rust] = [0, 1].map(|version| {
            let mut map = Map::new(&mut Rng(seed), &plan);
            let result = run(&mut map, version, &roots);
            portals += map.model.brush.portal_count;
            result
        });
        warnings += usize::from(c.1.contains("clipped away"));
        assert_eq!(rust.1, c.1, "round {round}");
        assert_eq!(rust.2, c.2, "round {round}");
        assert!(rust.0 == c.0, "round {round}");
    }
    println!("{portals} portals, {warnings} with warnings");
    assert!(portals > 100_000 && warnings > 50, "{portals}, {warnings}");
}

/// Columns whose floor has as many corners as a polygon can have, and more.
#[test]
fn round_rooms_match() {
    let _engine = engine();
    for sides in [5, 23, 40, 62, 63, 64, 65, 80] {
        let mut plan = Plan {
            nodes: Vec::new(),
            leafs: 3,
        };
        for i in 0..sides {
            let angle = i as f32 * std::f32::consts::TAU / sides as f32;
            let next = plan.nodes.len() as Child + 1;
            let normal = [angle.cos(), angle.sin(), 0.0];
            plan.nodes.push((normal, 5000.0, [-1, next]));
        }
        plan.nodes.push(([0.0, 0.0, 1.0], 0.0, [-2, -3]));
        let [c, rust] = [0, 1].map(|version| {
            let mut map = Map::new(&mut Rng(sides as u64), &plan);
            let result = run(&mut map, version, &[0]);
            let points = map.model.brush.portal_point_count;
            assert_eq!(points, if sides < 64 { sides * 2 } else { 0 });
            result
        });
        assert_eq!(c.1.contains("too many points"), sides >= 64, "{sides}");
        assert_eq!((rust.1, rust.2), (c.1, c.2), "{sides} sides");
        assert!(rust.0 == c.0, "{sides} sides");
    }
}

unsafe extern "C" {
    static mut mod_recalculatenodeboxes: u8;
}
