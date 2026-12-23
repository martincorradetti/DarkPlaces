//! Replaces `portals.c`; declared in `portals.h`.

use core::ffi::c_int;
use core::iter;

use dp_geometry::polygon::{Plane, Vec3};
use dp_geometry::portals::{
    self, Bounds, Found, MAX_PLANES, Map, OutOfPlanes, Portal, Results, Surface, View,
};

use crate::engine::{Con_Print, Con_Printf};
use crate::model::{Leaf, MapPlane, Model, Node};
use crate::raw::{length, slice, slice_mut};

/// The parts of a loaded map that the search needs.
struct Loaded<'a> {
    model: &'a Model,
    surfaces: &'a [crate::model::Surface],
    elements: &'a [[c_int; 3]],
    vertices: &'a [Vec3<f32>],
}

impl<'a> Loaded<'a> {
    /// # Safety
    ///
    /// The model must be a completely loaded map, which nothing changes while this
    /// is in use.
    unsafe fn new(model: &'a Model) -> Self {
        let mesh = &model.mesh;
        // SAFETY: the caller guarantees that these belong together.
        unsafe {
            Self {
                model,
                surfaces: slice(model.surfaces, length(model.surface_count)),
                elements: slice(mesh.elements, length(mesh.triangle_count)),
                vertices: slice(mesh.vertices, length(mesh.vertex_count)),
            }
        }
    }
}

impl<'a> Map for Loaded<'a> {
    type Node = &'a Node;
    type Leaf = &'a Leaf;

    fn node(&self, node: &'a Node) -> portals::Node<'_, Self> {
        // SAFETY: the model is loaded, so planes and children are valid, and what has
        // no plane is a leaf.
        unsafe {
            if let Some(plane) = node.place.plane.as_ref() {
                let [front, back] = node.children;
                return portals::Node::Split(&plane.plane, [&*front, &*back]);
            }
            let leaf = &*(&raw const *node).cast::<Leaf>();
            if leaf.cluster >= 0 {
                portals::Node::Leaf(leaf)
            } else {
                portals::Node::Closed
            }
        }
    }

    fn index(&self, leaf: &'a Leaf) -> usize {
        // SAFETY: all leafs of a model are in this array.
        unsafe { (&raw const *leaf).offset_from(self.model.brush.leafs) as usize }
    }

    fn bounds(&self, leaf: &'a Leaf) -> Bounds {
        leaf.place.bounds
    }

    fn surfaces(&self, leaf: &'a Leaf) -> &[i32] {
        // SAFETY: the model is loaded.
        unsafe { slice(leaf.surfaces, length(leaf.surface_count)) }
    }

    fn portals(&self, leaf: &'a Leaf) -> impl Iterator<Item = Portal<'_, &'a Leaf>> {
        // SAFETY: the model is loaded, so this is a valid list, and so is what it
        // refers to.
        let mut next = unsafe { leaf.place.portals.as_ref() };
        iter::from_fn(move || {
            let portal = next?;
            // SAFETY: as above.
            unsafe {
                next = portal.next.as_ref();
                Some(Portal {
                    plane: &portal.plane.plane,
                    axis: usize::try_from(portal.plane.axis)
                        .ok()
                        .filter(|&axis| axis < 3),
                    points: slice(portal.points, length(portal.point_count)),
                    to: &*portal.to,
                })
            }
        })
    }

    fn surface(&self, index: usize) -> Surface {
        let surface = &self.surfaces[index];
        let first = length(surface.first_triangle);
        Surface {
            bounds: surface.bounds,
            triangles: first..first + length(surface.triangle_count),
        }
    }

    fn triangle(&self, index: usize) -> [&Vec3<f32>; 3] {
        self.elements[index].map(|vertex| &self.vertices[vertex as usize])
    }
}

/// Finds which leafs, surfaces and triangles of a map can be seen from a point.
///
/// Found leafs and surfaces are listed and marked in a bit set; what is marked
/// already isn't listed. Found triangles are marked in two bit sets. Then
/// `updateleafsmins` and `updateleafsmaxs` are extended by the found leafs. The
/// lists, sets and bounds can be null if they aren't needed, but a set needs its
/// list.
///
/// # Safety
///
/// `model` must be null or completely loaded. The lists need room for all leafs
/// and surfaces, and the sets a bit for each leaf, surface or triangle, all of them
/// initialized. `visitingleafpvs` must be zero. The number of planes, and `eye`,
/// `boxmins` and `boxmaxs`, must be valid. What is written to must not overlap
/// anything else.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Portal_Visibility(
    model: *const Model,
    eye: *const Vec3<f32>,
    leaflist: *mut c_int,
    leafpvs: *mut u8,
    numleafspointer: *mut c_int,
    surfacelist: *mut c_int,
    surfacepvs: *mut u8,
    numsurfacespointer: *mut c_int,
    frustumplanes: *const MapPlane,
    numfrustumplanes: c_int,
    exact: c_int,
    boxmins: *const Vec3<f32>,
    boxmaxs: *const Vec3<f32>,
    updateleafsmins: *mut Vec3<f32>,
    updateleafsmaxs: *mut Vec3<f32>,
    shadowtrispvs: *mut u8,
    lighttrispvs: *mut u8,
    visitingleafpvs: *mut u8,
) {
    // SAFETY: the caller guarantees all of these.
    unsafe {
        let Some(model) = model.as_ref() else {
            Con_Print(c"Portal_Visibility: NULL model\n".as_ptr());
            return;
        };
        let Some(root) = model.brush.nodes.as_ref() else {
            Con_Print(c"Portal_Visibility: not a brush model\n".as_ptr());
            return;
        };

        let planes: Vec<Plane<f32>> = slice(frustumplanes, length(numfrustumplanes))
            .iter()
            .map(|plane| plane.plane)
            .collect();
        let view = View {
            eye: *eye,
            planes: &planes,
            bounds: Bounds {
                mins: *boxmins,
                maxs: *boxmaxs,
            },
            exact: exact != 0,
        };

        let bytes = |count: c_int| length(count).div_ceil(8);
        let leafs = model.brush.leaf_count;
        let found = |set: *mut u8, list: *mut c_int, count: c_int| {
            (!set.is_null())
                .then(|| Found::new(slice_mut(set, bytes(count)), slice_mut(list, length(count))))
        };
        let triangles = |set: *mut u8| {
            (!set.is_null()).then(|| slice_mut(set, bytes(model.mesh.triangle_count)))
        };
        let mut results = Results {
            leafs: found(leafpvs, leaflist, leafs),
            surfaces: found(surfacepvs, surfacelist, model.surface_count),
            triangles: [triangles(shadowtrispvs), triangles(lighttrispvs)],
            mins: updateleafsmins.as_mut(),
            maxs: updateleafsmaxs.as_mut(),
        };
        let visiting = slice_mut(visitingleafpvs, bytes(leafs));
        let done = portals::search(&Loaded::new(model), root, &view, visiting, &mut results);
        if done == Err(OutOfPlanes) {
            Con_Printf(
                c"Portal_RecursiveFlow: ran out of %d plane stack when recursing through portals\n"
                    .as_ptr(),
                MAX_PLANES as c_int,
            );
        }
        let count = |found: Option<Found>| found.map_or(0, |found| found.count() as c_int);
        if let Some(number) = numsurfacespointer.as_mut() {
            *number = count(results.surfaces);
        }
        if let Some(number) = numleafspointer.as_mut() {
            *number = count(results.leafs);
        }
    }
}
