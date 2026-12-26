//! Replaces the functions of `model_brush.c` that find places in a map: in which leaf
//! something is, what may be visible from there, and how much light there is. `model_t` has
//! pointers to them, which the rest of that file sets. It is still C.

use core::ffi::{c_int, c_void};
use core::ops::ControlFlow;
use core::ptr::{NonNull, null};

use dp_collision::bsp::{self, Closest, Map, Place, Sight};
use dp_math::matrix::Matrix;
use dp_math::plane::Plane;
use dp_math::vector::Vec3;
use dp_render::light_grid::{Grid, Light, Sample};

use crate::engine::{self, mod_q3bsp_tracelineofsight_brushes, r_novis, r_trippy};
use crate::model::{BLOCKS_VIEW, Leaf, MapPlane, Model, Node, TRANSLUCENT};
use crate::raw::{length, slice, slice_mut};
use crate::waiting::Waiting;

type Trace = dp_collision::trace::Trace<Option<NonNull<c_void>>, Option<NonNull<c_void>>>;

/// `SUPERCONTENTS_SOLID`
const SOLID: c_int = 1;

unsafe extern "C" {
    /// The size of memory from `Mem_Alloc`.
    pub(crate) fn Bridge_MemorySize(data: *mut c_void) -> usize;
    /// The sine of the angles from 0 to 319, where 256 is a full turn.
    static mod_md3_sin: [f32; 320];
}

const _: () = assert!(size_of::<MapPlane>() == size_of::<Plane>());

/// A map that is loaded.
#[derive(Clone, Copy)]
pub(crate) struct Loaded<'a> {
    pub(crate) model: &'a Model,
    /// The sizes of the arrays in bytes.
    planes_size: usize,
    leafs_size: usize,
}

impl<'a> Loaded<'a> {
    /// # Safety
    ///
    /// The model must be completely loaded, and nothing may change it while this is in use.
    #[inline(always)]
    pub(crate) unsafe fn new(model: *const Model) -> Self {
        // SAFETY: the caller guarantees this.
        let model = unsafe { &*model };
        Self {
            model,
            planes_size: length(model.brush.plane_count) * size_of::<MapPlane>(),
            leafs_size: length(model.brush.leaf_count) * size_of::<Leaf>(),
        }
    }

    /// A node by its number.
    #[inline(always)]
    fn node(&self, index: c_int) -> Option<*const Node> {
        let brush = &self.model.brush;
        let index = usize::try_from(index).ok()?;
        (index < length(brush.node_count) && !brush.nodes.is_null())
            .then(|| brush.nodes.wrapping_add(index))
    }

    /// The node at the top of the tree of this model.
    #[inline(always)]
    pub(crate) fn root(&self) -> Option<*const Node> {
        self.node(self.model.quake1.hulls[0].first_node)
    }

    /// The number of a leaf.
    #[inline(always)]
    fn index(&self, leaf: &Leaf) -> usize {
        let first = self.model.brush.leafs.addr();
        ((&raw const *leaf).addr() - first) / size_of::<Leaf>()
    }

    /// What may be visible from a cluster of leafs, one bit for each other cluster.
    #[inline(always)]
    fn visible(&self, cluster: c_int) -> Option<&'a [u8]> {
        let brush = &self.model.brush;
        let cluster = usize::try_from(cluster).ok()?;
        let size = length(brush.cluster_size);
        // The size of the array is a `c_int`, too.
        brush.cluster_count.checked_mul(brush.cluster_size)?;
        if cluster >= length(brush.cluster_count) || brush.clusters.is_null() {
            return None;
        }
        // SAFETY: the model is loaded, so this many bytes are there for each cluster.
        Some(unsafe { slice(brush.clusters.wrapping_add(cluster * size), size) })
    }

    /// Whether this cluster is in a set.
    #[inline(always)]
    fn contains(set: &[u8], cluster: usize) -> bool {
        set.get(cluster >> 3)
            .is_some_and(|bits| bits & 1 << (cluster & 7) != 0)
    }

    /// Whether a box touches a leaf that `visit` returns true for. The result is for C: 1
    /// or 0, or -1 if the box isn't one.
    ///
    /// # Safety
    ///
    /// Both corners must be readable.
    #[inline(always)]
    unsafe fn touches(
        &self,
        mins: *const Vec3,
        maxs: *const Vec3,
        visit: impl Fn(&'a Leaf) -> bool,
    ) -> c_int {
        let Some(root) = self.root() else {
            return 1;
        };
        // SAFETY: the caller guarantees this.
        let area = unsafe { (*mins, *maxs) };
        let found = bsp::leafs_in_box(self, root, area, &mut Waiting::new(), |leaf| {
            if visit(leaf) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
        found.map_or(-1, c_int::from)
    }

    /// Looks at the solid triangles in a leaf.
    fn triangles(&self, leaf: &Leaf, closest: &mut Closest) {
        let (brush, mesh) = (&self.model.brush, &self.model.mesh);
        // SAFETY: the model is loaded, so all of these are complete arrays.
        let (numbers, surfaces, elements, vertices) = unsafe {
            (
                slice(brush.leaf_surfaces, length(brush.leaf_surface_count)),
                slice(self.model.surfaces, length(self.model.surface_count)),
                slice(mesh.elements, length(mesh.triangle_count)),
                slice(mesh.vertices, length(mesh.vertex_count)),
            )
        };
        let first = leaf.surfaces.addr().wrapping_sub(numbers.as_ptr().addr()) / size_of::<c_int>();
        let numbers = numbers.get(first..).unwrap_or_default();
        for &number in numbers.iter().take(length(leaf.surface_count)) {
            let Some(surface) = surfaces.get(number as usize) else {
                continue;
            };
            // SAFETY: a texture of the model, or null.
            let solid = unsafe { surface.texture.as_ref() }
                .is_some_and(|texture| texture.contents & SOLID != 0);
            if !solid {
                continue;
            }
            let elements = elements.get(surface.first_triangle as usize..);
            let elements = elements.unwrap_or_default().iter();
            for corners in elements.take(length(surface.triangle_count)) {
                let [a, b, c] = corners.map(|i| vertices.get(i as usize));
                if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                    closest.triangle([a, b, c]);
                }
            }
        }
    }
}

impl<'a> Map for Loaded<'a> {
    type Node = *const Node;
    type Leaf = &'a Leaf;

    #[inline(always)]
    fn place(&self, node: *const Node) -> Place<'_, *const Node, &'a Leaf> {
        let brush = &self.model.brush;
        // SAFETY: the model is loaded, so nodes lead to nodes and leafs, which both start with
        // the plane. Planes and leafs are in these arrays.
        unsafe {
            let plane = (*node).place.plane;
            if !plane.is_null() {
                if plane.addr().wrapping_sub(brush.planes.addr()) >= self.planes_size {
                    return Place::Nothing;
                }
                return Place::Split(&*plane.cast::<Plane>(), (*node).children);
            }
            if node.addr().wrapping_sub(brush.leafs.addr()) >= self.leafs_size {
                return Place::Nothing;
            }
            Place::Leaf(&*node.cast::<Leaf>())
        }
    }
}

/// The leaf that a point is in, or null without a map.
///
/// # Safety
///
/// `model` must be null or completely loaded, and `p` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_PointInLeaf(model: *mut Model, p: *const Vec3) -> *const Leaf {
    if model.is_null() {
        return null();
    }
    // SAFETY: the caller guarantees this.
    let (map, point) = unsafe { (Loaded::new(model), *p) };
    match map.root().and_then(|root| bsp::leaf_at(&map, root, point)) {
        Some(leaf) => leaf,
        // The first one is solid.
        None => map.model.brush.leafs,
    }
}

/// How loud the four sounds of the surroundings are at a point.
///
/// # Safety
///
/// `model` must be null or completely loaded, `p` readable, and `out` writable for `outsize`
/// bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q1BSP_AmbientSoundLevelsForPoint(
    model: *mut Model,
    p: *const Vec3,
    out: *mut u8,
    outsize: c_int,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let leaf = Mod_BSP_PointInLeaf(model, p).as_ref();
        let sounds = leaf.map_or([0; 4], |leaf| leaf.ambient_sounds);
        let out = slice_mut(out, length(outsize));
        out.fill(0);
        for (out, sound) in out.iter_mut().zip(sounds) {
            *out = sound;
        }
    }
}

/// Writes down the clusters of all leafs that a box touches. Returns how many there are, also
/// if there wasn't enough space, or -1 if the map has none or the box isn't one.
///
/// # Safety
///
/// `model` must be completely loaded, the corners of the box readable, and `clusterlist`
/// writable for `maxclusters` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_FindBoxClusters(
    model: *mut Model,
    mins: *const Vec3,
    maxs: *const Vec3,
    maxclusters: c_int,
    clusterlist: *mut c_int,
) -> c_int {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let map = Loaded::new(model);
        let brush = &map.model.brush;
        let Some(root) = map.root().filter(|_| brush.cluster_count != 0) else {
            return -1;
        };
        let bits = length(brush.cluster_size) as u64 * 8;
        let list = slice_mut(clusterlist, length(maxclusters));
        let mut count = 0;
        let area = (*mins, *maxs);
        let found = bsp::leafs_in_box(&map, root, area, &mut Waiting::new(), |leaf| {
            if let Some(entry) = list.get_mut(count) {
                let known = u64::from(leaf.cluster as u32) < bits;
                *entry = if known { leaf.cluster } else { -1 };
            }
            count += 1;
            ControlFlow::Continue(())
        });
        found.map_or(-1, |_| count as c_int)
    }
}

/// Whether a box touches a cluster of a set.
///
/// # Safety
///
/// `model` must be completely loaded, `pvs` from this map, and the corners of the box
/// readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_BoxTouchingPVS(
    model: *mut Model,
    pvs: *const u8,
    mins: *const Vec3,
    maxs: *const Vec3,
) -> c_int {
    // SAFETY: the caller guarantees all of this. Each set has this size.
    unsafe {
        let map = Loaded::new(model);
        let brush = &map.model.brush;
        if brush.cluster_count == 0 {
            return 1;
        }
        let set = slice(pvs, length(brush.cluster_size));
        map.touches(mins, maxs, |leaf| {
            leaf.cluster >= 0 && Loaded::contains(set, leaf.cluster as usize)
        })
    }
}

/// Whether a box touches a leaf of a set with one bit for each.
///
/// # Safety
///
/// As for [`Mod_BSP_BoxTouchingPVS`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_BoxTouchingLeafPVS(
    model: *mut Model,
    pvs: *const u8,
    mins: *const Vec3,
    maxs: *const Vec3,
) -> c_int {
    // SAFETY: the caller guarantees all of this. The set is for all leafs.
    unsafe {
        let map = Loaded::new(model);
        let count = length(map.model.brush.leaf_count);
        if map.model.brush.leaf_count == 0 {
            return 1;
        }
        let set = slice(pvs, count.div_ceil(8));
        map.touches(mins, maxs, |leaf| Loaded::contains(set, map.index(leaf)))
    }
}

/// Whether a box touches a leaf of a set with one byte for each.
///
/// # Safety
///
/// As for [`Mod_BSP_BoxTouchingPVS`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_BoxTouchingVisibleLeafs(
    model: *mut Model,
    visibleleafs: *const u8,
    mins: *const Vec3,
    maxs: *const Vec3,
) -> c_int {
    // SAFETY: the caller guarantees all of this. The set is for all leafs.
    unsafe {
        let map = Loaded::new(model);
        if map.model.brush.leaf_count == 0 {
            return 1;
        }
        let set = slice(visibleleafs, length(map.model.brush.leaf_count));
        map.touches(mins, maxs, |leaf| {
            set.get(map.index(leaf))
                .is_some_and(|&visible| visible != 0)
        })
    }
}

/// Moves a point away from solid surfaces, until it is this far from all of them, but at
/// most ten times.
///
/// # Safety
///
/// `model` must be null or completely loaded, `in_` readable, and `out` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_FindNonSolidLocation(
    model: *mut Model,
    in_: *const Vec3,
    out: *mut Vec3,
    radius: f32,
) {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let mut center = *in_;
        if !model.is_null() {
            let map = Loaded::new(model);
            for _ in 0..10 {
                let mut closest = Closest::new(center, radius);
                if let Some(root) = map.root() {
                    bsp::leafs_around(&map, root, &mut closest, &mut |leaf, closest| {
                        map.triangles(leaf, closest);
                    });
                }
                let way = closest.way();
                // This makes a difference for -0.
                let by = way.unwrap_or_default();
                center = core::array::from_fn(|i| center[i] + by[i]);
                if way.is_none() {
                    break;
                }
            }
        }
        out.write(center);
    }
}

/// What may be visible from a point, or null if it is outside of the map.
///
/// # Safety
///
/// `model` must be completely loaded, and `p` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_GetPVS(model: *mut Model, p: *const Vec3) -> *const u8 {
    // SAFETY: the caller guarantees this.
    let (map, point) = unsafe { (Loaded::new(model), *p) };
    map.root()
        .and_then(|root| bsp::leaf_at(&map, root, point))
        .and_then(|leaf| map.visible(leaf.cluster))
        .map_or(null(), <[u8]>::as_ptr)
}

/// Finds everything that may be visible from the leafs near a point. `merge` adds this to
/// what is in the buffer. Allocates another buffer if that hasn't the right size. Returns
/// the size.
///
/// # Safety
///
/// `model` must be completely loaded, `org` readable, `pvsbuffer` a buffer from the engine's
/// memory or null, and `pool` a memory pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_BSP_FatPVS(
    model: *mut Model,
    org: *const Vec3,
    radius: f32,
    pvsbuffer: *mut *mut u8,
    pool: *mut c_void,
    merge: bool,
) -> usize {
    // SAFETY: the caller guarantees all of this. The buffer has the right size then.
    unsafe {
        let map = Loaded::new(model);
        let size = length(map.model.brush.cluster_size);
        if (*pvsbuffer).is_null() || Bridge_MemorySize((*pvsbuffer).cast()) != size {
            if !(*pvsbuffer).is_null() {
                // This can be from another map.
                engine::free((*pvsbuffer).cast(), c"model_brush.c", line!());
            }
            *pvsbuffer = engine::allocate(pool, size, c"model_brush.c", line!()).cast();
        }
        let set = slice_mut(*pvsbuffer, size);
        let known = r_novis.integer == 0
            && r_trippy.integer == 0
            && map.model.brush.cluster_count != 0
            && !Mod_BSP_GetPVS(model, org).is_null();
        let Some(root) = map.root().filter(|_| known) else {
            set.fill(0xff);
            return size;
        };
        if !merge {
            set.fill(0);
        }
        bsp::leafs_near(&map, root, *org, radius, &mut |leaf: &Leaf| {
            if let Some(visible) = map.visible(leaf.cluster) {
                for (all, more) in set.iter_mut().zip(visible) {
                    *all |= more;
                }
            }
        });
        size
    }
}

/// The light at a point. The first two are added to what is there. Maps without a grid only
/// set the first.
///
/// # Safety
///
/// `model` must be completely loaded, `p` readable, and the rest readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q3BSP_LightPoint(
    model: *mut Model,
    p: *const Vec3,
    ambientcolor: *mut Vec3,
    diffusecolor: *mut Vec3,
    diffusenormal: *mut Vec3,
) {
    // SAFETY: the caller guarantees all of this, and the engine fills the table at the
    // start.
    unsafe {
        let map = &(*model).quake3;
        if map.light_count == 0 {
            ambientcolor.write([1.0; 3]);
            return;
        }
        let place = Matrix(map.light_place).point(*p);
        let grid = Grid {
            samples: slice(map.light_samples.cast::<Sample>(), length(map.light_count)),
            size: map.light_size,
        };
        let mut light = Light {
            ambient: *ambientcolor,
            diffuse: *diffusecolor,
            normal: [0.0; 3],
        };
        grid.add_light(place, &mod_md3_sin, &mut light);
        ambientcolor.write(light.ambient);
        diffusecolor.write(light.diffuse);
        diffusenormal.write(light.normal);
    }
}

/// Whether something in a box may be visible from a point, because the line to `end` is
/// free, or only blocked inside of the box.
///
/// # Safety
///
/// `model` must be completely loaded, and the rest readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_Q3BSP_TraceLineOfSight(
    model: *mut Model,
    start: *const Vec3,
    end: *const Vec3,
    acceptmins: *const Vec3,
    acceptmaxs: *const Vec3,
) -> bool {
    // SAFETY: the caller guarantees all of this.
    unsafe {
        let is_in_box = |point: [f64; 3]| {
            let (mins, maxs) = ((*acceptmins).map(f64::from), (*acceptmaxs).map(f64::from));
            (0..3).all(|i| point[i] <= maxs[i] && point[i] >= mins[i])
        };
        if (*model).brush.submodel != 0 || mod_q3bsp_tracelineofsight_brushes.integer != 0 {
            let mut trace = Trace::new();
            if let Some(line) = (*model).trace_line {
                line(
                    model,
                    null(),
                    null(),
                    (&raw mut trace).cast(),
                    start,
                    end,
                    BLOCKS_VIEW,
                    0,
                    TRANSLUCENT,
                );
            }
            // These traces don't tell where they end, so only the origin counts.
            return trace.fraction == 1.0 || is_in_box(trace.end);
        }
        let map = Loaded::new(model);
        let end = (*end).map(f64::from);
        let sight = match map.node(0) {
            Some(first) => {
                let start = (*start).map(f64::from);
                bsp::look(&map, first, start, end, &|leaf: &Leaf| leaf.cluster < 0)
            }
            None => Sight::Open,
        };
        is_in_box(match sight {
            Sight::Blocked(place) => place,
            Sight::Open | Sight::Solid => end,
        })
    }
}
