//! Replaces the functions of `model_brush.c` that complete the tree of a map: what is above each
//! node, what is inside of it, and the openings between its leafs. The functions that load maps call
//! them.

use core::ffi::{c_int, c_void};
use core::ptr;

use dp_geometry::openings::{self, Openings, Place};
use dp_geometry::polygon::Vec3;
use dp_geometry::portals::Bounds;

use crate::engine::{Con_Printf, Host_Error, Setting};
use crate::model::{Leaf, MapPlane, Model, Node, Portal};
use crate::pool::{Pool, PoolArray};
use crate::raw::{length, slice};

unsafe extern "C" {
    /// The model that is loaded now.
    static loadmodel: *mut Model;
    /// Whether the boxes around nodes and leafs are calculated from the openings.
    static mut mod_recalculatenodeboxes: Setting;
}

/// The nodes and leafs of a map.
#[derive(Clone, Copy)]
struct Tree {
    model: *mut Model,
    nodes: *mut Node,
    node_count: usize,
    leafs: *mut Leaf,
    leaf_count: usize,
}

impl Tree {
    /// # Safety
    ///
    /// The model must have all of its nodes and leafs, and keep them while this is in use.
    unsafe fn new(model: *mut Model) -> Self {
        // SAFETY: the caller guarantees this.
        let brush = unsafe { &(*model).brush };
        Self {
            model,
            nodes: brush.nodes.cast_mut(),
            node_count: length(brush.node_count),
            leafs: brush.leafs.cast_mut(),
            leaf_count: length(brush.leaf_count),
        }
    }

    /// The number of a node or leaf, if it is one.
    fn find(&self, node: *const Node) -> Option<Place> {
        let index = |first: usize, size: usize, count: usize| {
            let distance = node.addr().checked_sub(first)?;
            (distance % size == 0 && distance / size < count).then_some(distance / size)
        };
        // The arrays aren't empty, because a pointer is in one of them.
        index(self.nodes.addr(), size_of::<Node>(), self.node_count)
            .map(Place::Node)
            .or_else(|| {
                index(self.leafs.addr(), size_of::<Leaf>(), self.leaf_count).map(Place::Leaf)
            })
    }

    /// What is in a leaf: the contents of its brushes, and of its curves.
    ///
    /// # Safety
    ///
    /// The model must have all of its brushes and surfaces, and there must be such a leaf.
    unsafe fn set_leaf_contents(&self, leaf: usize) {
        // SAFETY: the caller guarantees this. The lists of the leaf belong to the model.
        unsafe {
            let model = &*self.model;
            let leaf = self.leafs.add(leaf);
            let brushes = slice(model.brush.brushes, length(model.brush.brush_count));
            let surfaces = slice(model.surfaces, length(model.surface_count));
            let mut contents = 0;
            for &i in slice((*leaf).brushes, length((*leaf).brush_count)) {
                let texture = brushes.get(i as usize).map(|brush| brush.texture);
                let texture = texture.and_then(|texture| texture.as_ref());
                contents |= texture.map_or(0, |texture| texture.contents);
            }
            for &i in slice((*leaf).surfaces, length((*leaf).surface_count)) {
                let surface = surfaces.get(i as usize);
                if let Some(surface) = surface.filter(|surface| surface.collision[1] != 0) {
                    (*leaf).has_collision_surfaces = 1;
                    contents |= surface
                        .texture
                        .as_ref()
                        .map_or(0, |texture| texture.contents);
                }
            }
            (*leaf).contents = contents;
        }
    }

    /// Sets what is above each place below `root`, and what is inside of it. Returns false if some
    /// place is below itself.
    ///
    /// # Safety
    ///
    /// As for [`set_leaf_contents`](Self::set_leaf_contents).
    unsafe fn complete(&self, root: *const Node, parent: *const Node) -> bool {
        enum Step {
            /// Goes to a place, from the node above it.
            Enter(*const Node, *const Node),
            /// Goes back to a node when both of its children are complete.
            Leave(usize),
        }
        // Whether each node was entered, and whether it is complete.
        let mut states = vec![(false, false); self.node_count];
        let mut steps = vec![Step::Enter(root, parent)];
        while let Some(step) = steps.pop() {
            // SAFETY: `find` only returns numbers of nodes and leafs that exist. Both start with the
            // same fields.
            unsafe {
                match step {
                    Step::Enter(node, parent) => match self.find(node) {
                        None => return false,
                        Some(Place::Leaf(leaf)) => {
                            (*self.leafs.add(leaf)).place.parent = parent;
                            self.set_leaf_contents(leaf);
                        }
                        Some(Place::Node(index)) => {
                            (*self.nodes.add(index)).place.parent = parent;
                            match states[index] {
                                (false, _) => {
                                    states[index].0 = true;
                                    let [front, back] = (*node).children;
                                    steps.push(Step::Leave(index));
                                    steps.push(Step::Enter(back, node));
                                    steps.push(Step::Enter(front, node));
                                }
                                (true, false) => return false,
                                // Two nodes have the same child, and the last one counts.
                                (true, true) => {}
                            }
                        }
                    },
                    Step::Leave(index) => {
                        states[index].1 = true;
                        let node = self.nodes.add(index);
                        let [front, back] = (*node).children.map(|child| (*child).contents);
                        (*node).contents = front | back;
                    }
                }
            }
        }
        true
    }

    /// Copies the tree. `None` if something in it doesn't exist.
    ///
    /// # Safety
    ///
    /// The nodes must be complete.
    unsafe fn copy(&self) -> Option<Vec<openings::Node>> {
        // SAFETY: the caller guarantees this. Each node has a plane.
        let nodes = unsafe { slice(self.nodes.cast_const(), self.node_count) };
        let copy = |node: &Node| {
            let [front, back] = node.children.map(|child| self.find(child));
            Some(openings::Node {
                // SAFETY: as above.
                plane: unsafe { node.place.plane.as_ref() }?.plane,
                children: [front?, back?],
            })
        };
        nodes.iter().map(copy).collect()
    }

    /// Finds the openings between leafs, and gives them to the model.
    ///
    /// # Safety
    ///
    /// The model must have a complete tree.
    unsafe fn add_openings(&self) -> Result<(), &'static str> {
        let warn = |text: &'static str| {
            let format = c"^3Mod_BSP_RecursiveNodePortals: WARNING: %.*s\n";
            // SAFETY: the format fits the arguments, and the text has this length.
            unsafe { Con_Printf(format.as_ptr(), text.len() as c_int, text.as_ptr()) };
        };
        // SAFETY: the caller guarantees all of this. `Openings` only knows leafs that exist, and
        // nothing else uses the model now.
        unsafe {
            let nodes = self.copy().ok_or("corrupt node hierarchy")?;
            let root = usize::try_from((*self.model).quake1.hulls[0].first_node);
            let root = root.unwrap_or(usize::MAX);
            let found = Openings::find(&nodes, self.leaf_count, root, warn)?;

            for i in 0..self.leaf_count {
                (*self.leafs.add(i)).place.portals = ptr::null();
            }
            if mod_recalculatenodeboxes.integer != 0 {
                self.set_bounds(&found);
            }

            // Space outside of the map has no openings.
            let is_inside = |leaf: usize| (*self.leafs.add(leaf)).cluster >= 0;
            let inside = |opening: &openings::Opening| opening.leafs.into_iter().all(is_inside);
            let (mut count, mut point_count) = (0, 0);
            for opening in found.iter().filter(inside) {
                count += 2;
                point_count += 2 * opening.points.len();
            }
            let pool = Pool::new((*self.model).pool, c"model_brush.c");
            let list = pool.list::<Portal>(count);
            let points = PoolArray::<Vec3<f32>>::new(pool, point_count).leak();
            let brush = &mut (*self.model).brush;
            brush.portal_count = count as c_int;
            brush.portals = list;
            brush.portal_point_count = point_count as c_int;
            brush.portal_points = points;

            let (mut next, mut next_point) = (list, points);
            for opening in found.iter().filter(inside) {
                let [front, back] = opening.leafs.map(|leaf| self.leafs.add(leaf));
                let there = opening.points.iter();
                let mut add = |from: *mut Leaf, to, plane, points: &mut dyn Iterator<Item = _>| {
                    let first = next_point;
                    let mut bounds: Option<Bounds> = None;
                    for point in points {
                        let point: &[f64; 3] = point;
                        let point = point.map(|x| x as f32);
                        next_point.write(point);
                        next_point = next_point.add(1);
                        let place = Bounds {
                            mins: point,
                            maxs: point,
                        };
                        bounds = Some(bounds.map_or(place, |bounds| bounds.union(&place)));
                    }
                    next.write(Portal {
                        next: (*from).place.portals,
                        from,
                        to,
                        point_count: opening.points.len() as c_int,
                        points: first,
                        bounds: bounds.unwrap_or(Bounds {
                            mins: [0.0; 3],
                            maxs: [0.0; 3],
                        }),
                        plane: MapPlane::new(plane),
                        trace_time: 0.0,
                    });
                    (*from).place.portals = next;
                    next = next.add(1);
                };
                let plane = opening.plane;
                add(back, front, plane, &mut there.clone());
                add(front, back, plane.flipped(), &mut there.rev());
            }
        }
        Ok(())
    }

    /// Calculates the boxes around leafs and nodes.
    ///
    /// # Safety
    ///
    /// The nodes and leafs must be the ones that `found` was made of.
    unsafe fn set_bounds(&self, found: &Openings) {
        // SAFETY: the caller guarantees this.
        unsafe {
            let mut nodes: Vec<_> = (0..self.node_count)
                .map(|i| (*self.nodes.add(i)).place.bounds)
                .collect();
            let mut leafs: Vec<_> = (0..self.leaf_count)
                .map(|i| (*self.leafs.add(i)).place.bounds)
                .collect();
            found.set_bounds(&mut nodes, &mut leafs);
            for (i, bounds) in nodes.into_iter().enumerate() {
                (*self.nodes.add(i)).place.bounds = bounds;
            }
            for (i, bounds) in leafs.into_iter().enumerate() {
                (*self.leafs.add(i)).place.bounds = bounds;
            }
        }
    }
}

/// Sets what is above each place of the model that is loaded now, starting with `node`, and what is
/// inside of it. Returns false if there is something wrong with its tree.
///
/// # Safety
///
/// As for [`Mod_BSP_LoadNodes_RecursiveSetParent`].
pub(crate) unsafe fn complete_tree(node: *const Node, parent: *const Node) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { Tree::new(loadmodel).complete(node, parent) }
}

/// The highest number of a leaf below `node`, and one more. 0 if there is none.
///
/// # Safety
///
/// `node` must belong to a complete tree of the model that is loaded now.
#[cfg(feature = "model_brush_quake3")]
pub(crate) unsafe fn count_leafs(node: *const Node) -> usize {
    // SAFETY: the caller guarantees this. `find` only returns numbers of nodes that exist.
    unsafe {
        let tree = Tree::new(loadmodel);
        let mut visited = vec![false; tree.node_count];
        let mut waiting = vec![node];
        let mut count = 0;
        while let Some(node) = waiting.pop() {
            match tree.find(node) {
                Some(Place::Leaf(leaf)) => count = count.max(leaf + 1),
                Some(Place::Node(index)) if !visited[index] => {
                    visited[index] = true;
                    waiting.extend((*node).children);
                }
                _ => {}
            }
        }
        count
    }
}

/// Finds the openings between the leafs of the model that is loaded now, or tells what is wrong.
///
/// # Safety
///
/// The model must have a complete tree.
pub(crate) unsafe fn make_portals() -> Result<(), &'static str> {
    // SAFETY: the caller guarantees this.
    unsafe { Tree::new(loadmodel).add_openings() }
}

/// Sets what is above each place below `node`, and what is inside of it. Parts of a map can have a
/// number for `node` that it doesn't have, and then this does nothing.
///
/// # Safety
///
/// `node` must be null or belong to the model that is loaded now, which must have all of its nodes,
/// leafs, brushes and surfaces.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_LoadNodes_RecursiveSetParent(node: *mut Node, parent: *mut Node) {
    // SAFETY: the caller guarantees this. `Host_Error` leaves with `longjmp`, but
    // nothing here has a destructor.
    unsafe {
        let is_there = Tree::new(loadmodel).find(node).is_some();
        if is_there && !complete_tree(node, parent) {
            let name = (&raw const (*loadmodel).name).cast::<c_void>();
            Host_Error(
                c"Mod_BSP_LoadNodes: %s has a corrupt node hierarchy".as_ptr(),
                name,
            );
        }
    }
}

/// Finds the openings between the leafs of the model that is loaded now.
///
/// # Safety
///
/// The model must have a complete tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_MakePortals() {
    // SAFETY: as above.
    unsafe {
        if let Err(problem) = make_portals() {
            let format = c"Mod_BSP_RecursiveNodePortals: %.*s".as_ptr();
            Host_Error(format, problem.len() as c_int, problem.as_ptr());
        }
    }
}
