//! Replaces `svbsp.c`; declared in `svbsp.h`.

use core::ffi::{c_int, c_void};

use dp_geometry::polygon::Vec3;
use dp_geometry::shadow::{Counts, MAX_POINTS, Node, Purpose, ShadowTree};

use crate::raw;

/// `svbsp_t`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs, reason = "see svbsp.h")]
pub struct SvBsp {
    pub origin: Vec3<f32>,
    pub numnodes: c_int,
    pub maxnodes: c_int,
    pub nodes: *mut Node,
    pub ranoutofnodes: c_int,
    pub stat_occluders: Counts,
    pub stat_queries: Counts,
}

// What C makes of svbsp.h on a 64-bit machine.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<SvBsp>() == 72 && size_of::<Node>() == 32);

/// `fragmentcallback`
pub type FragmentCallback = unsafe extern "C" fn(*mut c_void, c_int, *mut SvBsp, c_int, *const f32);

impl SvBsp {
    /// # Safety
    ///
    /// `nodes` must be null or point to `maxnodes` initialized nodes that
    /// nothing else uses while the tree is alive.
    unsafe fn tree<'a>(&self) -> ShadowTree<'a> {
        ShadowTree {
            origin: self.origin,
            // SAFETY: same contract as this function.
            nodes: unsafe { raw::slice_mut(self.nodes, raw::length(self.maxnodes)) },
            len: raw::length(self.numnodes),
            ran_out_of_nodes: self.ranoutofnodes != 0,
            occluders: self.stat_occluders,
            queries: self.stat_queries,
        }
    }

    fn update(&mut self, tree: &ShadowTree) {
        self.numnodes = tree.len as c_int;
        self.ranoutofnodes = tree.ran_out_of_nodes.into();
        self.stat_occluders = tree.occluders;
        self.stat_queries = tree.queries;
    }
}

/// Prepares a tree. With space for fewer than three nodes it reports that it ran
/// out of them, and polygons are ignored.
///
/// # Safety
///
/// `b` must be writable, `origin` readable for three values, and `nodes` must
/// point to `maxnodes` initialized nodes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SVBSP_Init(
    b: *mut SvBsp,
    origin: *const f32,
    maxnodes: c_int,
    nodes: *mut Node,
) {
    let mut result = SvBsp {
        // SAFETY: the caller guarantees three values.
        origin: unsafe { origin.cast::<Vec3<f32>>().read() },
        numnodes: 0,
        maxnodes,
        nodes,
        ranoutofnodes: 1,
        stat_occluders: Counts::default(),
        stat_queries: Counts::default(),
    };
    // SAFETY: the caller guarantees the nodes.
    let nodes = unsafe { raw::slice_mut(nodes, raw::length(maxnodes)) };
    if let Some(tree) = ShadowTree::new(result.origin, nodes) {
        result.update(&tree);
    }
    // SAFETY: the caller guarantees that it is writable.
    unsafe { b.write(result) };
}

/// Finds which parts of a polygon are lit, and optionally adds its shadow.
///
/// Returns 0 if there are too few or too many points, otherwise the sum of 1 if
/// some of it is in shadow and 2 if some of it is lit.
///
/// # Safety
///
/// `b` must have been initialized by [`SVBSP_Init`] and its nodes still be
/// there. `points` must be readable for `numpoints` points. The callback, if
/// there is one, must not access the tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SVBSP_AddPolygon(
    b: *mut SvBsp,
    numpoints: c_int,
    points: *const f32,
    insertoccluder: c_int,
    fragmentcallback: Option<FragmentCallback>,
    fragmentcallback_pointer1: *mut c_void,
    fragmentcallback_number1: c_int,
) -> c_int {
    let numpoints = raw::length(numpoints);
    if numpoints > MAX_POINTS {
        return 0;
    }
    // SAFETY: the caller guarantees the points.
    let points = unsafe { raw::slice(points.cast::<Vec3<f32>>(), numpoints) };
    let purpose = match insertoccluder {
        0 => Purpose::Query,
        _ => Purpose::Occlude,
    };

    // SAFETY: the caller guarantees a tree that nothing else uses.
    let mut tree = unsafe { (*b).tree() };
    if tree.len < ShadowTree::MIN_NODES {
        return 0;
    }
    let visibility = tree.add(points, purpose, |fragment| {
        if let Some(callback) = fragmentcallback {
            // SAFETY: the caller guarantees that it can be called like this.
            unsafe {
                callback(
                    fragmentcallback_pointer1,
                    fragmentcallback_number1,
                    b,
                    fragment.len() as c_int,
                    fragment.as_ptr().cast(),
                );
            }
        }
    });
    // SAFETY: as above.
    unsafe { (*b).update(&tree) };
    visibility.map_or(0, |v| c_int::from(v.shadowed) | c_int::from(v.lit) << 1)
}
