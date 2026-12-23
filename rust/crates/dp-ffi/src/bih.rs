//! Replaces `bih.c`; declared in `bih.h`.

use core::ffi::c_int;

use dp_geometry::bih::{Leaf, Node, build, leafs_in_box};
use dp_geometry::polygon::Vec3;

use crate::raw;

/// `BIH_RENDERTRIANGLE`
const RENDER_TRIANGLE: i32 = 6;

/// `bih_t`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs, reason = "see bih.h")]
pub struct Bih {
    pub numleafs: c_int,
    pub leafs: *mut Leaf,
    pub numnodes: c_int,
    pub nodes: *mut Node,
    pub rootnode: c_int,
    pub mins: Vec3<f32>,
    pub maxs: Vec3<f32>,
    pub maxnodes: c_int,
    pub error: c_int,
    pub leafsort: *mut c_int,
    pub leafsortscratch: *mut c_int,
}

// What C makes of bih.h on a 64-bit machine.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Bih>() == 88 && size_of::<Node>() == 60 && size_of::<Leaf>() == 40);

/// Builds the tree. Returns 1, `BIHERROR_OUT_OF_NODES`, if there are too few
/// nodes, otherwise 0.
///
/// # Safety
///
/// `bih` must be writable, `leafs` readable for `numleafs` leafs, and `nodes`,
/// `temp_leafsort` and `temp_leafsortscratch` must point to `maxnodes`,
/// `numleafs` and `numleafs` initialized values. None of them may overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BIH_Build(
    bih: *mut Bih,
    numleafs: c_int,
    leafs: *mut Leaf,
    maxnodes: c_int,
    nodes: *mut Node,
    temp_leafsort: *mut c_int,
    temp_leafsortscratch: *mut c_int,
) -> c_int {
    let count = raw::length(numleafs);
    // SAFETY: the caller guarantees all of these.
    let built = unsafe {
        build(
            raw::slice(leafs, count),
            raw::slice_mut(nodes, raw::length(maxnodes)),
            raw::slice_mut(temp_leafsort, count),
            raw::slice_mut(temp_leafsortscratch, count),
        )
    };
    let error = c_int::from(!built.complete);
    // SAFETY: the caller guarantees that it is writable.
    unsafe {
        bih.write(Bih {
            numleafs,
            leafs,
            numnodes: built.nodes as c_int,
            nodes,
            rootnode: 0,
            mins: built.mins,
            maxs: built.maxs,
            maxnodes,
            error,
            leafsort: temp_leafsort,
            leafsortscratch: temp_leafsortscratch,
        });
    }
    error
}

/// Lists the triangles for rendering that touch a box. Returns how many there
/// are, which can be more than `maxtriangles`, but lists no more than that.
///
/// # Safety
///
/// `bih` must have been built by [`BIH_Build`] and its nodes and leafs still be
/// there. `trianglelist_idx` must be writable for `maxtriangles` values, and
/// `trianglelist_surf` too unless it is null. `mins` and `maxs` must be readable
/// for three values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BIH_GetTriangleListForBox(
    bih: *const Bih,
    maxtriangles: c_int,
    trianglelist_idx: *mut c_int,
    trianglelist_surf: *mut c_int,
    mins: *const f32,
    maxs: *const f32,
) -> c_int {
    // SAFETY: the caller guarantees all of these.
    let (nodes, leafs, root, bounds) = unsafe {
        let bih = &*bih;
        (
            raw::slice(bih.nodes, raw::length(bih.numnodes)),
            raw::slice(bih.leafs, raw::length(bih.numleafs)),
            raw::length(bih.rootnode),
            [&*mins.cast::<Vec3<f32>>(), &*maxs.cast()],
        )
    };
    let mut count = 0;
    leafs_in_box(nodes, leafs, root, bounds, &mut |leaf| {
        if leaf.kind != RENDER_TRIANGLE {
            return;
        }
        if count < raw::length(maxtriangles) {
            // SAFETY: the caller guarantees space for `maxtriangles` values.
            unsafe {
                trianglelist_idx.add(count).write(leaf.item);
                if !trianglelist_surf.is_null() {
                    trianglelist_surf.add(count).write(leaf.surface);
                }
            }
        }
        count += 1;
    });
    count as c_int
}
