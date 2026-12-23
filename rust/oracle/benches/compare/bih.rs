use std::ffi::c_int;
use std::hint::black_box;
use std::mem::MaybeUninit;

use dp_ffi::bih::*;
use dp_geometry::bih::{Leaf, Node};
use dp_oracle::{Rng, bih::*};

use crate::Bench;

const LEAFS: usize = 10_000;

/// A map's worth of triangles.
fn leafs() -> Vec<Leaf> {
    let mut rng = Rng(7);
    (0..LEAFS)
        .map(|i| {
            let mins = [(); 3].map(|()| (rng.signed() * 2_048.0) as f32);
            Leaf {
                kind: 6,
                mins,
                maxs: mins.map(|v| v + (rng.signed().abs() * 64.0) as f32),
                item: i as i32,
                ..Leaf::default()
            }
        })
        .collect()
}

pub fn run(bench: &Bench) {
    let mut leafs = leafs();
    let (mut nodes_c, mut nodes_rust) = (
        vec![Node::default(); LEAFS + 1],
        vec![Node::default(); LEAFS + 1],
    );
    let mut temporary = vec![0; 2 * LEAFS];
    let (order, scratch) = temporary.split_at_mut(LEAFS);
    let (order, scratch) = (order.as_mut_ptr(), scratch.as_mut_ptr());
    let (count, max, leafs) = (LEAFS as c_int, LEAFS as c_int + 1, leafs.as_mut_ptr());
    let (mut c, mut rust) = (MaybeUninit::uninit(), MaybeUninit::uninit());

    let mut build_c = || {
        // SAFETY: the arguments describe the vectors.
        unsafe {
            black_box(c_BIH_Build(
                c.as_mut_ptr(),
                count,
                leafs,
                max,
                nodes_c.as_mut_ptr(),
                order,
                scratch,
            ))
        };
    };
    let mut build_rust = || {
        // SAFETY: as above.
        unsafe {
            black_box(BIH_Build(
                rust.as_mut_ptr(),
                count,
                leafs,
                max,
                nodes_rust.as_mut_ptr(),
                order,
                scratch,
            ))
        };
    };
    bench.compare("BIH_Build 10000 leafs", &mut build_c, &mut build_rust);
    build_c();
    build_rust();

    let (mut items, mut surfaces) = (vec![0; 256], vec![0; 256]);
    let (items, surfaces) = (items.as_mut_ptr(), surfaces.as_mut_ptr());
    let (mins, maxs) = ([-100.0_f32; 3], [100.0_f32; 3]);
    bench.compare(
        "BIH_GetTriangleListForBox",
        // SAFETY: the tree was built above, and there is space for 256 results.
        &mut || unsafe {
            black_box(c_BIH_GetTriangleListForBox(
                c.as_ptr(),
                256,
                items,
                surfaces,
                mins.as_ptr(),
                maxs.as_ptr(),
            ));
        },
        // SAFETY: as above.
        &mut || unsafe {
            black_box(BIH_GetTriangleListForBox(
                rust.as_ptr(),
                256,
                items,
                surfaces,
                mins.as_ptr(),
                maxs.as_ptr(),
            ));
        },
    );
}
