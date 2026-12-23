//! `bih.c` against its Rust replacement: whole trees and search results are
//! compared, with floats bit for bit.

use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::null_mut;

use dp_ffi::bih::*;
use dp_geometry::bih::{Leaf, Node};
use dp_oracle::{Rng, bih::*};

fn leafs(rng: &mut Rng) -> Vec<Leaf> {
    let count = 1 + match rng.below(4) {
        0 => rng.below(12),
        1 => rng.below(2_000),
        _ => rng.below(200),
    };
    // Snapping makes many centres equal, which is what decides the splits.
    let snap = [0.0, 32.0, 256.0][rng.below(3)];
    let scale = [(); 3].map(|()| [0.0, 1.0, 500.0][rng.below(3)]);
    (0..count)
        .map(|i| {
            let mut leaf = Leaf {
                kind: 4 + rng.below(3) as i32,
                texture: rng.below(9) as i32,
                surface: rng.below(99) as i32,
                item: i as i32,
                ..Leaf::default()
            };
            for (axis, scale) in scale.iter().enumerate() {
                let mut at = rng.signed() * scale;
                if snap > 0.0 {
                    at = (at / snap).round() * snap;
                }
                leaf.mins[axis] = (at - rng.below(20) as f64) as f32;
                leaf.maxs[axis] = (at + rng.below(20) as f64) as f32;
            }
            leaf
        })
        .collect()
}

struct Tree {
    bih: Bih,
    nodes: Vec<Node>,
}

type Build = unsafe extern "C" fn(
    *mut Bih,
    c_int,
    *mut Leaf,
    c_int,
    *mut Node,
    *mut c_int,
    *mut c_int,
) -> c_int;
type Search = unsafe extern "C" fn(
    *const Bih,
    c_int,
    *mut c_int,
    *mut c_int,
    *const f32,
    *const f32,
) -> c_int;

fn make(build: Build, leafs: &mut [Leaf], max: usize) -> Tree {
    let mut nodes = vec![
        Node {
            kind: 77,
            ..Node::default()
        };
        max
    ];
    let (mut order, mut scratch) = (vec![0; leafs.len()], vec![0; leafs.len()]);
    let mut bih = MaybeUninit::uninit();
    // SAFETY: the arguments describe the vectors, and `build` fills in `bih`.
    let (result, bih) = unsafe {
        let result = build(
            bih.as_mut_ptr(),
            leafs.len() as c_int,
            leafs.as_mut_ptr(),
            max as c_int,
            nodes.as_mut_ptr(),
            order.as_mut_ptr(),
            scratch.as_mut_ptr(),
        );
        (result, bih.assume_init())
    };
    assert_eq!(result, bih.error);
    Tree { bih, nodes }
}

/// The kind, bounds and contents of a node.
type NodeBits = (i32, [u32; 6], [i32; 8]);

fn describe(tree: &Tree) -> (Vec<u32>, Vec<NodeBits>) {
    let Bih {
        numleafs,
        numnodes,
        rootnode,
        mins,
        maxs,
        maxnodes,
        error,
        ..
    } = tree.bih;
    let mut fields = [numleafs, numnodes, rootnode, maxnodes, error]
        .map(|v| v as u32)
        .to_vec();
    fields.extend([mins, maxs].as_flattened().iter().map(|v| v.to_bits()));
    let nodes = tree.nodes.iter().map(|n| {
        let [a, b, c] = n.mins.map(f32::to_bits);
        let [d, e, f] = n.maxs.map(f32::to_bits);
        (n.kind, [a, b, c, d, e, f], n.data)
    });
    (fields, nodes.collect())
}

fn search(
    search: Search,
    bih: &Bih,
    max: usize,
    surfaces: bool,
    mins: &[f32; 3],
    maxs: &[f32; 3],
) -> (c_int, Vec<c_int>) {
    let mut out = vec![-9; 2 * max];
    let (items, second) = out.split_at_mut(max);
    let second = if surfaces {
        second.as_mut_ptr()
    } else {
        null_mut()
    };
    // SAFETY: there is space for `max` results in both lists.
    let count = unsafe {
        search(
            bih,
            max as c_int,
            items.as_mut_ptr(),
            second,
            mins.as_ptr(),
            maxs.as_ptr(),
        )
    };
    (count, out)
}

#[test]
fn trees_and_searches_match() {
    let mut rng = Rng(12);
    let (mut failed, mut overflowed, mut found) = (0, 0, 0);
    for case in 0..5_000 {
        let mut leafs = leafs(&mut rng);
        let max = match case % 8 {
            0 => 1 + rng.below(leafs.len()),
            _ => leafs.len() + 1,
        };
        let c = make(c_BIH_Build, &mut leafs, max);
        let rust = make(BIH_Build, &mut leafs, max);
        assert!(
            describe(&rust) == describe(&c),
            "case {case}: {} leafs, {max} nodes",
            leafs.len()
        );
        if c.bih.error != 0 {
            failed += 1;
            continue; // searching this tree in C might never end
        }
        for _ in 0..40 {
            let mins = [(); 3].map(|()| (rng.signed() * 500.0) as f32);
            let size = [2.0, 100.0, 1_000.0][rng.below(3)];
            let maxs = mins.map(|v| v + (rng.signed().abs() * size) as f32);
            let (max, surfaces) = ([0, 3, 256][rng.below(3)], rng.below(4) > 0);
            let expected = search(
                c_BIH_GetTriangleListForBox,
                &c.bih,
                max,
                surfaces,
                &mins,
                &maxs,
            );
            let actual = search(
                BIH_GetTriangleListForBox,
                &rust.bih,
                max,
                surfaces,
                &mins,
                &maxs,
            );
            assert_eq!(actual, expected, "case {case}");
            overflowed += usize::from(expected.0 as usize > max);
            found += usize::from(expected.0 > 0);
        }
    }
    assert!(
        failed > 100 && overflowed > 1_000 && found > 5_000,
        "{failed} {overflowed} {found}"
    );
}
