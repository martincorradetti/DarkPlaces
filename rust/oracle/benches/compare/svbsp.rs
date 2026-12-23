use std::ffi::c_int;
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::svbsp::*;
use dp_geometry::polygon::Vec3;
use dp_geometry::shadow::{Counts, Node};
use dp_oracle::{Rng, svbsp::*};

use crate::Bench;

const MAX: usize = 1 << 14;

fn tree(nodes: &mut [Node]) -> SvBsp {
    SvBsp {
        origin: [0.0; 3],
        numnodes: 0,
        maxnodes: nodes.len() as c_int,
        nodes: nodes.as_mut_ptr(),
        ranoutofnodes: 0,
        stat_occluders: Counts::default(),
        stat_queries: Counts::default(),
    }
}

pub fn run(bench: &Bench) {
    let mut rng = Rng(6);
    // Triangles around the light, about the size and distance of map surfaces.
    let triangles: Vec<[Vec3<f32>; 3]> = (0..200)
        .map(|_| {
            let centre = [(); 3].map(|()| rng.signed() * 512.0);
            [(); 3].map(|()| centre.map(|v| (v + rng.signed() * 64.0) as f32))
        })
        .collect();
    let (mut nodes_c, mut nodes_rust) = (vec![Node::default(); MAX], vec![Node::default(); MAX]);
    let (mut c, mut rust) = (tree(&mut nodes_c), tree(&mut nodes_rust));
    let origin = [1.0_f32, 2.0, 3.0];

    // The occluders come first because the queries need the finished tree.
    for (name, occlude) in [("200 occluders", 1), ("200 queries", 0)] {
        bench.compare(
            &format!("SVBSP {name}"),
            // SAFETY: the tree has MAX nodes, and each triangle three points.
            &mut || unsafe {
                if occlude == 1 {
                    c_SVBSP_Init(&mut c, origin.as_ptr(), MAX as c_int, c.nodes);
                }
                for t in &triangles {
                    black_box(c_SVBSP_AddPolygon(
                        &mut c,
                        3,
                        t.as_ptr().cast(),
                        occlude,
                        None,
                        null_mut(),
                        0,
                    ));
                }
            },
            // SAFETY: as above.
            &mut || unsafe {
                if occlude == 1 {
                    SVBSP_Init(&mut rust, origin.as_ptr(), MAX as c_int, rust.nodes);
                }
                for t in &triangles {
                    black_box(SVBSP_AddPolygon(
                        &mut rust,
                        3,
                        t.as_ptr().cast(),
                        occlude,
                        None,
                        null_mut(),
                        0,
                    ));
                }
            },
        );
    }
}
